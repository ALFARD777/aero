use super::OAuth;
use crate::locale::tr;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use eframe::egui;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
use windows_sys::Win32::{
    Foundation::{CRYPT_E_NOT_FOUND, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CertCloseStore, CertEnumCertificatesInStore,
        CertOpenSystemStoreW, CryptProtectData, CryptUnprotectData,
    },
};

const CALLBACK: &str = "/oauth/callback";
const WAIT: Duration = Duration::from_secs(180);
static VAULT: Mutex<()> = Mutex::new(());

type Result<T> = std::result::Result<T, String>;
type Response = ureq::http::Response<ureq::Body>;

#[derive(Deserialize)]
struct Resource {
    resource: String,
    authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

#[derive(Deserialize)]
struct Provider {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: Option<String>,
    #[serde(default)]
    code_challenge_methods_supported: Vec<String>,
    #[serde(default)]
    authorization_response_iss_parameter_supported: bool,
}

#[derive(Deserialize)]
struct Registration {
    client_id: String,
    token_endpoint_auth_method: Option<String>,
    client_secret: Option<String>,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    token_type: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Credential {
    client_id: String,
    token_endpoint: String,
    access_token: String,
    expires_at: Option<u64>,
    refresh_token: Option<String>,
}

fn https(value: &str) -> Result<Url> {
    Url::parse(value)
        .ok()
        .filter(|url| {
            url.scheme() == "https"
                && url.host().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
        })
        .ok_or_else(|| {
            tr(
                "OAuth требует безопасный URL HTTPS без учётных данных.",
                "OAuth requires an HTTPS URL without embedded credentials.",
            )
            .into()
        })
}

fn windows_roots() -> io::Result<ureq::tls::RootCerts> {
    let store = unsafe { CertOpenSystemStoreW(0, windows_sys::w!("ROOT")) };
    if store.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut roots = Vec::new();
    let mut context = std::ptr::null();
    loop {
        // Enumeration frees the previous context, so copy its DER before advancing.
        context = unsafe { CertEnumCertificatesInStore(store, context) };
        if context.is_null() {
            let error = io::Error::last_os_error();
            unsafe { CertCloseStore(store, 0) };
            if error.raw_os_error() != Some(CRYPT_E_NOT_FOUND) {
                return Err(error);
            }
            if roots.is_empty() {
                return Err(io::Error::other(tr(
                    "Хранилище корневых сертификатов пусто",
                    "The root certificate store is empty",
                )));
            }
            return Ok(roots.into());
        }
        let der = unsafe {
            std::slice::from_raw_parts((*context).pbCertEncoded, (*context).cbCertEncoded as usize)
        };
        roots.push(ureq::tls::Certificate::from_der(der).to_owned());
    }
}

fn web() -> Result<ureq::Agent> {
    let roots = windows_roots().map_err(|error| {
        format!(
            "{}: {error}",
            tr("Корневые сертификаты Windows", "Windows root certificates")
        )
    })?;
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(roots)
        .build();
    Ok(ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into())
}

fn network(_: ureq::Error) -> String {
    tr(
        "Не удалось связаться с сервером OAuth. Проверьте сеть и сертификат.",
        "Could not reach the OAuth server. Check your connection and its certificate.",
    )
    .into()
}

fn data<T: DeserializeOwned>(mut response: Response, stage: &str) -> Result<T> {
    if !response.status().is_success() {
        return Err(format!("{stage}: HTTP {}.", response.status().as_u16()));
    }
    response
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_json()
        .map_err(|_| format!("{stage}: {}.", tr("некорректный ответ", "invalid response")))
}

fn metadata<T: DeserializeOwned>(agent: &ureq::Agent, urls: &[Url], stage: &str) -> Result<T> {
    let mut last_status = 404;
    for url in urls {
        let response = agent.get(url.as_str()).call().map_err(network)?;
        last_status = response.status().as_u16();
        if response.status().is_success() {
            return data(response, stage);
        }
    }
    Err(format!("{stage}: HTTP {last_status}."))
}

fn well_known(base: &Url, suffix: &str, insert: bool) -> Url {
    let mut url = base.clone();
    let path = if base.path() == "/" {
        ""
    } else {
        base.path().trim_end_matches('/')
    };
    if insert {
        url.set_path(&format!("/.well-known/{suffix}{path}"));
    } else {
        url.set_path(&format!("{path}/.well-known/{suffix}"));
    }
    url.set_query(None);
    url
}

fn challenge(headers: &ureq::http::HeaderMap) -> (Option<String>, Option<String>) {
    for header in headers.get_all("www-authenticate").iter() {
        let Ok(value) = header.to_str() else { continue };
        for parsed in http_auth::ChallengeParser::new(value).flatten() {
            if parsed.scheme.eq_ignore_ascii_case("bearer") {
                let param = |name| {
                    parsed
                        .params
                        .iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, value)| value.to_unescaped())
                };
                let (metadata, scope) = (param("resource_metadata"), param("scope"));
                if metadata.is_some() || scope.is_some() {
                    return (metadata, scope);
                }
            }
        }
    }
    (None, None)
}

fn discover(agent: &ureq::Agent, resource: &Url) -> Result<(Provider, String)> {
    let response = agent
        .post(resource.as_str())
        .header("Accept", "application/json, text/event-stream")
        .send_json(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                "clientInfo": {"name": "Aero", "version": env!("CARGO_PKG_VERSION")}}
        }))
        .map_err(network)?;
    let (advertised, scope) = if response.status().as_u16() == 401 {
        challenge(response.headers())
    } else {
        (None, None)
    };
    drop(response);
    let urls = if let Some(url) = advertised {
        vec![https(&url)?]
    } else {
        let path = well_known(resource, "oauth-protected-resource", true);
        let mut root = resource.clone();
        root.set_path("/.well-known/oauth-protected-resource");
        root.set_query(None);
        if path == root {
            vec![root]
        } else {
            vec![path, root]
        }
    };
    let info: Resource = metadata(
        agent,
        &urls,
        tr("Метаданные MCP-сервера", "MCP resource metadata"),
    )?;
    if https(&info.resource)? != *resource {
        return Err(tr(
            "Метаданные OAuth указывают на другой MCP-сервер.",
            "OAuth metadata identifies a different MCP resource.",
        )
        .into());
    }
    let issuer = info.authorization_servers.first().ok_or_else(|| {
        tr(
            "MCP-сервер не указал поставщика OAuth.",
            "The MCP server did not advertise an OAuth provider.",
        )
        .to_owned()
    })?;
    let base = https(issuer)?;
    if base.query().is_some() {
        return Err(tr(
            "Адрес поставщика OAuth содержит параметры запроса.",
            "The OAuth issuer URL contains a query.",
        )
        .into());
    }
    let mut urls = vec![
        well_known(&base, "oauth-authorization-server", true),
        well_known(&base, "openid-configuration", true),
    ];
    if base.path() != "/" {
        urls.push(well_known(&base, "openid-configuration", false));
    }
    let provider: Provider = metadata(
        agent,
        &urls,
        tr("Метаданные поставщика OAuth", "OAuth provider metadata"),
    )?;
    if provider.issuer != *issuer
        || !provider
            .code_challenge_methods_supported
            .iter()
            .any(|method| method == "S256")
    {
        return Err(tr(
            "Поставщик OAuth не подтвердил свой адрес или поддержку PKCE S256.",
            "The OAuth provider did not confirm its issuer or PKCE S256 support.",
        )
        .into());
    }
    Ok((
        provider,
        scope.unwrap_or_else(|| info.scopes_supported.join(" ")),
    ))
}

fn secret() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| {
        tr(
            "Не удалось создать секрет OAuth.",
            "Could not generate an OAuth secret.",
        )
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn token_request(agent: &ureq::Agent, endpoint: &Url, params: &[(&str, &str)]) -> Result<Token> {
    let response = agent
        .post(endpoint.as_str())
        .send_form(params.iter().copied())
        .map_err(network)?;
    let token: Token = data(
        response,
        tr("Получение токена OAuth", "OAuth token request"),
    )?;
    if !token.token_type.eq_ignore_ascii_case("bearer") || !valid_bearer(&token.access_token) {
        return Err(tr(
            "Поставщик OAuth вернул некорректный Bearer-токен.",
            "The OAuth provider returned an invalid bearer token.",
        )
        .into());
    }
    Ok(token)
}

fn valid_bearer(token: &str) -> bool {
    let core = token.trim_end_matches('=');
    !core.is_empty()
        && core
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/".contains(&byte))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Credential {
    fn update(&mut self, token: Token) {
        self.access_token = token.access_token;
        self.expires_at = token
            .expires_in
            .map(|seconds| now().saturating_add(seconds));
        if token.refresh_token.is_some() {
            self.refresh_token = token.refresh_token;
        }
    }
}

pub enum Progress {
    Browser(Url),
    Done(Result<Credential>),
}

pub struct Attempt {
    pub progress: mpsc::Receiver<Progress>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn start(url: String, options: OAuth, ctx: egui::Context) -> Result<Attempt> {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    std::thread::Builder::new()
        .name("aero-mcp-oauth".into())
        .spawn(move || {
            let result = sign_in(&url, &options, &worker_cancel, |url| {
                let sent = sender.send(Progress::Browser(url)).is_ok();
                ctx.request_repaint();
                sent
            });
            let _ = sender.send(Progress::Done(result));
            ctx.request_repaint();
        })
        .map_err(|error| {
            format!(
                "{}: {error}",
                tr("Не удалось запустить OAuth", "Could not start OAuth")
            )
        })?;
    Ok(Attempt {
        progress: receiver,
        cancel,
    })
}

fn sign_in(
    url: &str,
    options: &OAuth,
    cancel: &AtomicBool,
    open: impl FnOnce(Url) -> bool,
) -> Result<Credential> {
    let resource = https(url)?;
    let agent = web()?;
    let (provider, default_scopes) = discover(&agent, &resource)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let mut authorization = https(&provider.authorization_endpoint)?;
    let token_endpoint = https(&provider.token_endpoint)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(callback_error)?;
    listener.set_nonblocking(true).map_err(callback_error)?;
    let redirect = Url::parse(&format!(
        "http://127.0.0.1:{}{CALLBACK}",
        listener.local_addr().map_err(callback_error)?.port()
    ))
    .expect("valid loopback redirect");
    let scopes = if options.scopes.trim().is_empty() {
        &default_scopes
    } else {
        options.scopes.trim()
    };
    let client_id = if options.client_id.trim().is_empty() {
        let endpoint = provider.registration_endpoint.as_deref().ok_or_else(|| {
            tr(
                "Автоматическая регистрация недоступна. Укажите Client ID в настройках сервера.",
                "Automatic registration is unavailable. Enter a Client ID in the server settings.",
            )
            .to_owned()
        })?;
        let mut request = json!({
            "client_name": "Aero", "redirect_uris": [redirect.as_str()],
            "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"],
            "token_endpoint_auth_method": "none"
        });
        if !scopes.is_empty() {
            request["scope"] = json!(scopes);
        }
        let response = agent
            .post(https(endpoint)?.as_str())
            .send_json(request)
            .map_err(network)?;
        if response.status() == ureq::http::StatusCode::FORBIDDEN {
            return Err(tr(
                "Поставщик OAuth запретил автоматическую регистрацию Aero (HTTP 403).",
                "The OAuth provider denied automatic registration for Aero (HTTP 403).",
            )
            .into());
        }
        let registration: Registration = data(
            response,
            tr("Регистрация OAuth-клиента", "OAuth client registration"),
        )?;
        if registration.client_id.is_empty()
            || registration.client_secret.is_some()
            || registration
                .token_endpoint_auth_method
                .as_deref()
                .is_some_and(|method| method != "none")
        {
            return Err(tr(
                "Поставщик не вернул публичный OAuth-клиент.",
                "The provider did not register a public OAuth client.",
            )
            .into());
        }
        registration.client_id
    } else {
        options.client_id.trim().to_owned()
    };

    let state = secret()?;
    let verifier = secret()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let params = [
        ("response_type", "code"),
        ("client_id", &client_id),
        ("redirect_uri", redirect.as_str()),
        ("resource", resource.as_str()),
        ("state", &state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ];
    if authorization
        .query_pairs()
        .any(|(key, _)| key == "scope" || params.iter().any(|(name, _)| key == *name))
    {
        return Err(tr(
            "Адрес входа содержит зарезервированные параметры OAuth.",
            "The authorization URL contains reserved OAuth parameters.",
        )
        .into());
    }
    authorization.query_pairs_mut().extend_pairs(params);
    if !scopes.is_empty() {
        authorization.query_pairs_mut().append_pair("scope", scopes);
    }
    if !open(authorization) {
        return Err(cancelled());
    }
    let code = await_callback(listener, &redirect, &state, &provider, cancel)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let token = token_request(
        &agent,
        &token_endpoint,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("client_id", &client_id),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", &verifier),
            ("resource", resource.as_str()),
        ],
    )?;
    let mut credential = Credential {
        client_id,
        token_endpoint: token_endpoint.into(),
        access_token: String::new(),
        expires_at: None,
        refresh_token: None,
    };
    credential.update(token);
    Ok(credential)
}

fn cancelled() -> String {
    tr("Вход в MCP отменён.", "MCP sign-in was cancelled.").into()
}

fn callback_error(error: io::Error) -> String {
    format!(
        "{}: {error}",
        tr("Локальный OAuth callback", "Local OAuth callback")
    )
}

fn await_callback(
    listener: TcpListener,
    redirect: &Url,
    state: &str,
    provider: &Provider,
    cancel: &AtomicBool,
) -> Result<String> {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                if let Ok(Some(outcome)) = handle_callback(&mut stream, redirect, state, provider) {
                    return outcome;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80))
            }
            Err(error) => return Err(callback_error(error)),
        }
    }
    Err(tr(
        "Время ожидания входа истекло. Попробуйте ещё раз.",
        "Sign-in timed out. Try again.",
    )
    .into())
}

fn handle_callback(
    stream: &mut TcpStream,
    redirect: &Url,
    state: &str,
    provider: &Provider,
) -> io::Result<Option<Result<String>>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while request.len() < 8192 && Instant::now() < deadline {
        let received = stream.read(&mut chunk)?;
        if received == 0 {
            return Ok(None);
        }
        request.extend_from_slice(&chunk[..received]);
        if request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
            break;
        }
    }
    let Some(line) = std::str::from_utf8(&request).ok().and_then(|headers| {
        let (head, _) = headers.split_once("\r\n\r\n")?;
        head.lines().next()
    }) else {
        return Ok(None);
    };
    let mut parts = line.split_whitespace();
    let outcome = match (parts.next(), parts.next(), parts.next()) {
        (Some("GET"), Some(target), Some("HTTP/1.1" | "HTTP/1.0")) => {
            callback(target, redirect, state, provider)
        }
        _ => None,
    };
    let (status, body) = match &outcome {
        Some(Ok(_)) => (
            "200 OK",
            tr(
                "Ответ получен. Вернитесь в Aero, чтобы завершить вход.",
                "Response received. Return to Aero to finish signing in.",
            ),
        ),
        Some(Err(_)) => (
            "400 Bad Request",
            tr(
                "Не удалось войти. Вернитесь в Aero.",
                "Sign-in failed. Return to Aero.",
            ),
        ),
        None => ("404 Not Found", "Not found"),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    Ok(outcome)
}

fn callback(
    target: &str,
    redirect: &Url,
    state: &str,
    provider: &Provider,
) -> Option<Result<String>> {
    if target.split_once('?')?.0 != CALLBACK {
        return None;
    }
    let url = redirect.join(target).ok()?;
    let pairs: Vec<_> = url.query_pairs().collect();
    let unique = |key| {
        let mut values = pairs
            .iter()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| value.as_ref());
        let value = values.next()?;
        values.next().is_none().then_some(value)
    };
    if unique("state") != Some(state) {
        return None;
    }
    let issuer = unique("iss");
    if issuer != Some(&provider.issuer)
        && (provider.authorization_response_iss_parameter_supported
            || pairs.iter().any(|(name, _)| name == "iss"))
    {
        return Some(Err(tr(
            "Ответ получен от другого поставщика OAuth.",
            "The response identifies a different OAuth issuer.",
        )
        .into()));
    }
    if pairs.iter().any(|(name, _)| name == "error") {
        return Some(Err(tr(
            "Поставщик OAuth не разрешил вход.",
            "The OAuth provider did not authorize sign-in.",
        )
        .into()));
    }
    Some(
        unique("code")
            .filter(|code| !code.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                tr(
                    "В ответе OAuth нет действительного кода.",
                    "The OAuth response did not contain a valid code.",
                )
                .into()
            }),
    )
}

fn vault(config: &Path, name: &str, url: &str, options: &OAuth) -> PathBuf {
    let key = json!([name, url, options]);
    config
        .with_file_name("mcp-oauth")
        .join(format!("{:x}.token", Sha256::digest(key.to_string())))
}

fn storage(error: impl std::fmt::Display) -> String {
    format!(
        "{}: {error}",
        tr("Хранилище OAuth", "OAuth credential store")
    )
}

fn crypt(bytes: &[u8], path: &Path, encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(storage)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let key = path
        .file_name()
        .and_then(|name| name.to_str())
        .expect("ASCII credential key");
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: key.len() as u32,
        pbData: key.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // DPAPI reads input and owns the output allocation until LocalFree.
    unsafe {
        let success = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if success == 0 {
            return Err(storage(io::Error::last_os_error()));
        }
        if output.pbData.is_null() {
            return Err(storage(tr("пустые данные DPAPI", "empty DPAPI output")));
        }
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let bytes = data.to_vec();
        data.fill(0);
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

fn write(path: &Path, credential: &Credential) -> Result<()> {
    let parent = path.parent().expect("credential directory");
    fs::create_dir_all(parent).map_err(storage)?;
    let encrypted = crypt(
        &serde_json::to_vec(credential).map_err(storage)?,
        path,
        true,
    )?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(storage)?;
    file.write_all(&encrypted).map_err(storage)?;
    file.as_file().sync_all().map_err(storage)?;
    file.persist(path).map_err(storage)?;
    Ok(())
}

fn try_vault() -> Result<MutexGuard<'static, ()>> {
    VAULT.try_lock().map_err(|_| {
        tr(
            "Хранилище OAuth занято. Попробуйте ещё раз.",
            "OAuth credential store is busy. Try again.",
        )
        .into()
    })
}

pub fn store(
    config: &Path,
    name: &str,
    url: &str,
    options: &OAuth,
    credential: &Credential,
) -> Result<()> {
    let _guard = try_vault()?;
    write(&vault(config, name, url, options), credential)
}

pub fn has_login(config: &Path, name: &str, url: &str, options: &OAuth) -> Result<bool> {
    vault(config, name, url, options)
        .try_exists()
        .map_err(storage)
}

pub fn sign_out(config: &Path, name: &str, url: &str, options: &OAuth) -> Result<()> {
    let _guard = try_vault()?;
    match fs::remove_file(vault(config, name, url, options)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(storage(error)),
    }
}

pub fn access_token(config: &Path, name: &str, url: &str, options: &OAuth) -> Result<String> {
    let path = vault(config, name, url, options);
    let sign_in = || {
        tr(
            "Войдите в аккаунт в Настройках → MCP.",
            "Sign in under Settings → MCP.",
        )
        .to_owned()
    };
    if !path.try_exists().map_err(storage)? {
        return Err(sign_in());
    }
    let _guard = VAULT.lock().map_err(storage)?;
    let encrypted = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(sign_in()),
        Err(error) => return Err(storage(error)),
    };
    let mut credential: Credential =
        serde_json::from_slice(&crypt(&encrypted, &path, false)?).map_err(storage)?;
    if credential
        .expires_at
        .is_some_and(|expires| expires <= now().saturating_add(30))
    {
        let refresh_token = credential.refresh_token.as_deref().ok_or_else(sign_in)?;
        let endpoint = https(&credential.token_endpoint)?;
        let resource = https(url)?;
        let token = token_request(
            &web()?,
            &endpoint,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("client_id", &credential.client_id),
                ("resource", resource.as_str()),
            ],
        )
        .map_err(|error| format!("{error} {}", sign_in()))?;
        credential.update(token);
        write(&path, &credential)?;
    }
    if !valid_bearer(&credential.access_token) {
        return Err(sign_in());
    }
    Ok(format!("Bearer {}", credential.access_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_requires_the_matching_state_and_issuer() {
        let provider: Provider = serde_json::from_value(json!({
            "issuer": "https://auth.example",
            "authorization_endpoint": "https://auth.example/auth",
            "token_endpoint": "https://auth.example/token",
            "authorization_response_iss_parameter_supported": true
        }))
        .unwrap();
        let redirect = Url::parse("http://127.0.0.1:12345/oauth/callback").unwrap();
        let submit = |path| callback(path, &redirect, "correct", &provider);
        assert!(submit("/other?state=correct&code=code").is_none());
        assert!(submit("/oauth/callback?state=wrong&code=code").is_none());
        assert!(submit("/oauth/callback?state=correct&state=correct&code=code").is_none());
        assert!(
            submit("/oauth/callback?state=correct&code=code")
                .unwrap()
                .is_err()
        );
        assert!(
            submit("/oauth/callback?state=correct&code=code&iss=https%3A%2F%2Fwrong.example")
                .unwrap()
                .is_err()
        );
        assert_eq!(
            submit("/oauth/callback?state=correct&code=code&iss=https%3A%2F%2Fauth.example")
                .unwrap()
                .unwrap(),
            "code"
        );
    }

    #[test]
    fn credentials_are_protected_and_only_the_bearer_header_reaches_acp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let resource = "https://example.test/mcp";
        let options = OAuth {
            client_id: "native-client".into(),
            scopes: "read".into(),
        };
        let credential = Credential {
            client_id: options.client_id.clone(),
            token_endpoint: "https://auth.example/token".into(),
            access_token: "example-access-token".into(),
            refresh_token: Some("example-refresh-token".into()),
            expires_at: Some(now() + 300),
        };
        let server = serde_json::from_value(json!({
            "type": "http", "name": "work", "url": resource, "oauth": options,
            "headers": [{"name": "X-Mode", "value": "test"}]
        }))
        .unwrap();
        let servers = super::super::save(&path, &[], vec![server]).unwrap();
        store(&path, "work", resource, &options, &credential).unwrap();
        let bytes = fs::read(vault(&path, "work", resource, &options)).unwrap();
        assert!(
            !bytes
                .windows(credential.access_token.len())
                .any(|part| part == credential.access_token.as_bytes())
        );
        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains(&credential.access_token)
        );
        let wire = super::super::for_session(&path, servers, |warning| panic!("{warning}"));
        assert_eq!(
            json!(wire),
            json!([{
                "type": "http", "name": "work", "url": resource,
                "headers": [{"name":"X-Mode","value":"test"},{"name":"Authorization","value":"Bearer example-access-token"}]
            }])
        );
        sign_out(&path, "work", resource, &options).unwrap();
        assert!(!has_login(&path, "work", resource, &options).unwrap());
    }

    #[test]
    fn discovery_reads_the_bearer_challenge_and_constructs_path_metadata() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.append("www-authenticate", r#"Basic realm="example", Bearer scope="read write", resource_metadata="https://example.test/metadata""#.parse().unwrap());
        assert_eq!(
            challenge(&headers),
            (
                Some("https://example.test/metadata".into()),
                Some("read write".into())
            )
        );
        let url = https("https://example.test/team/a%20b").unwrap();
        assert_eq!(
            well_known(&url, "openid-configuration", true).as_str(),
            "https://example.test/.well-known/openid-configuration/team/a%20b"
        );
        assert_eq!(
            well_known(&url, "openid-configuration", false).as_str(),
            "https://example.test/team/a%20b/.well-known/openid-configuration"
        );
    }
}
