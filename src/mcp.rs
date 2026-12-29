use crate::locale::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fs::File, io, path::Path};

#[cfg(windows)]
pub mod oauth;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    mcp_servers: Vec<Server>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Server {
    Stdio {
        name: String,
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: Vec<Setting>,
    },
    Remote {
        #[serde(rename = "type")]
        transport: Transport,
        name: String,
        url: String,
        #[serde(default)]
        headers: Vec<Setting>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oauth: Option<OAuth>,
    },
}

impl Server {
    pub fn name(&self) -> &str {
        match self {
            Self::Stdio { name, .. } | Self::Remote { name, .. } => name,
        }
    }

    pub fn oauth(&self) -> Option<(&str, &OAuth)> {
        match self {
            Self::Remote {
                url,
                oauth: Some(oauth),
                ..
            } => Some((url, oauth)),
            _ => None,
        }
    }
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OAuth {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scopes: String,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Http,
    Sse,
}

impl Transport {
    fn capability(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Sse => "sse",
        }
    }
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    pub value: String,
}

pub fn load(path: &Path) -> Result<Vec<Server>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let config: Config = serde_json::from_reader(io::BufReader::new(file)).map_err(|error| {
        if error.is_io() {
            return format!("{}: {error}", path.display());
        }
        format!(
            "{}: {} ({} {}, {} {}).",
            path.display(),
            tr("Некорректная конфигурация MCP", "Invalid MCP configuration"),
            tr("строка", "line"),
            error.line(),
            tr("столбец", "column"),
            error.column()
        )
    })?;
    validate(&config.mcp_servers).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(config.mcp_servers)
}

pub(crate) fn validate(servers: &[Server]) -> Result<(), String> {
    let mut names = HashSet::new();
    for (index, server) in servers.iter().enumerate() {
        let name = server.name().trim();
        let invalid_endpoint = match server {
            Server::Stdio { command, .. } => (!Path::new(command).is_absolute()).then(|| {
                tr(
                    "для stdio нужен абсолютный путь к исполняемому файлу",
                    "stdio requires an absolute executable path",
                )
            }),
            Server::Remote { url, .. } => (!url::Url::parse(url).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.fragment().is_none()
            }))
            .then(|| {
                tr(
                    "нужен URL HTTP(S) без учётных данных и фрагмента",
                    "expected an HTTP(S) URL without credentials or a fragment",
                )
            }),
        };
        let problem = if name.is_empty() || !names.insert(name) {
            Some(tr(
                "имя сервера должно быть непустым и уникальным",
                "the server name must be nonempty and unique",
            ))
        } else {
            invalid_endpoint.or_else(|| match server {
                Server::Remote {
                    transport,
                    url,
                    headers,
                    oauth: Some(_),
                    ..
                } => {
                    if *transport != Transport::Http
                        || !url::Url::parse(url).is_ok_and(|url| url.scheme() == "https")
                    {
                        Some(tr(
                            "для OAuth нужен HTTPS-сервер с транспортом HTTP",
                            "OAuth requires an HTTPS server using HTTP transport",
                        ))
                    } else if headers
                        .iter()
                        .any(|header| header.name.trim().eq_ignore_ascii_case("authorization"))
                    {
                        Some(tr(
                            "удалите заголовок Authorization: его добавляет OAuth",
                            "remove the Authorization header: OAuth sets it",
                        ))
                    } else {
                        None
                    }
                }
                _ => None,
            })
        };
        if let Some(problem) = problem {
            return Err(format!(
                "{}{}: {problem}.",
                tr("Сервер MCP №", "MCP server #"),
                index + 1
            ));
        }
    }
    Ok(())
}

pub fn save(path: &Path, previous: &[Server], servers: Vec<Server>) -> Result<Vec<Server>, String> {
    validate(&servers)?;
    if load(path)? != previous {
        return Err(tr(
            "Файл MCP изменился вне Aero. Обновите список перед сохранением.",
            "The MCP file changed outside Aero. Reload the list before saving.",
        )
        .into());
    }
    let config = Config {
        mcp_servers: servers,
    };
    let write = || -> io::Result<()> {
        let parent = path.parent().unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(file.as_file_mut(), &config)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    };
    write().map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(config.mcp_servers)
}

pub fn check_transports(servers: &[Server], capabilities: &Value) -> Result<(), String> {
    for server in servers {
        if let Server::Remote {
            name, transport, ..
        } = server
        {
            let transport = transport.capability();
            if capabilities[transport].as_bool() != Some(true) {
                return Err(format!(
                    "{}: {name} ({transport}).",
                    tr(
                        "Агент не поддерживает транспорт сервера MCP",
                        "The agent does not support the MCP server transport",
                    )
                ));
            }
        }
    }
    Ok(())
}

pub fn for_session(path: &Path, servers: Vec<Server>, mut warn: impl FnMut(String)) -> Vec<Server> {
    servers
        .into_iter()
        .filter_map(|mut server| {
            if let Some((url, options)) = server.oauth() {
                #[cfg(windows)]
                let token = oauth::access_token(path, server.name(), url, options);
                #[cfg(not(windows))]
                let token: Result<String, String> = {
                    let _ = (path, url, options);
                    Err(tr(
                        "OAuth в Aero доступен только на Windows.",
                        "Aero supports OAuth on Windows only.",
                    )
                    .into())
                };
                match token {
                    Ok(value) => {
                        if let Server::Remote { headers, oauth, .. } = &mut server {
                            headers.push(Setting {
                                name: "Authorization".into(),
                                value,
                            });
                            *oauth = None;
                        }
                    }
                    Err(reason) => {
                        warn(format!(
                            "{} {}: {reason}",
                            tr("Сервер MCP пропущен:", "MCP server skipped:"),
                            server.name()
                        ));
                        return None;
                    }
                }
            }
            Some(server)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn missing_config_is_optional_but_invalid_config_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        assert!(load(&path).unwrap().is_empty());
        for server in [
            json!({"name":"local","command":"relative.exe"}),
            json!({"name":"remote","type":"websocket","url":"https://example.test/mcp"}),
            json!({"name":"local","type":"http","command":dir.path().join("server")}),
            json!({"name":"remote","type":"http","url":"file:///mcp"}),
        ] {
            fs::write(&path, json!({"mcpServers":[server]}).to_string()).unwrap();
            assert!(load(&path).is_err());
        }
        let remote = json!({"name":"remote","type":"http","url":"https://example.test/mcp"});
        fs::write(&path, json!({"mcpServers":[remote, remote]}).to_string()).unwrap();
        assert!(load(&path).is_err());
    }

    #[test]
    fn remote_transports_require_separate_agent_capabilities() {
        let config: Config = serde_json::from_value(json!({"mcpServers":[
            {"name":"remote","type":"http","url":"https://example.test/mcp"},
            {"name":"legacy","type":"sse","url":"https://example.test/events"}
        ]}))
        .unwrap();
        assert!(check_transports(&config.mcp_servers, &Value::Null).is_err());
        assert!(check_transports(&config.mcp_servers, &json!({"http":true})).is_err());
        assert!(check_transports(&config.mcp_servers, &json!({"http":true,"sse":true})).is_ok());
    }

    #[test]
    fn oauth_requires_https_http_and_owns_the_authorization_header() {
        let config = |server: Value| {
            let config: Config = serde_json::from_value(json!({"mcpServers": [server]})).unwrap();
            validate(&config.mcp_servers)
        };
        assert!(
            config(json!({
                "name":"work", "type":"http", "url":"https://example.test/mcp", "oauth":{}
            }))
            .is_ok()
        );
        for (transport, endpoint, headers) in [
            ("sse", "https://example.test/mcp", json!([])),
            ("http", "http://example.test/mcp", json!([])),
            (
                "http",
                "https://example.test/mcp",
                json!([{"name":" authorization ","value":"old"}]),
            ),
        ] {
            assert!(
                config(json!({
                    "name":"work", "type":transport, "url":endpoint, "headers":headers, "oauth":{}
                }))
                .is_err()
            );
        }
    }

    #[test]
    fn signed_out_oauth_server_does_not_block_other_servers() {
        let dir = tempfile::tempdir().unwrap();
        let config: Config = serde_json::from_value(json!({"mcpServers": [
            {"name":"protected", "type":"http", "url":"https://example.test/mcp", "oauth":{}},
            {"name":"public", "type":"http", "url":"https://example.test/public"}
        ]}))
        .unwrap();
        let mut warnings = Vec::new();
        let active = for_session(
            &dir.path().join("mcp.json"),
            config.mcp_servers,
            |warning| warnings.push(warning),
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("protected"));
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].name(), "public");
    }

    #[test]
    fn saves_edits_and_removals_in_the_existing_acp_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let command = dir.path().join("server with spaces");
        let config = json!({"mcpServers":[
            {"name":"local","command":command,"args":["", "with spaces"],"env":[{"name":"MODE","value":"demo"}]},
            {"name":"remote","type":"http","url":"https://example.test/mcp","headers":[{"name":"X-Mode","value":"demo"}]},
            {"name":"legacy","type":"sse","url":"https://example.test/events","headers":[]}
        ]});
        let mut servers: Config = serde_json::from_value(config.clone()).unwrap();
        let saved = save(&path, &[], std::mem::take(&mut servers.mcp_servers)).unwrap();
        assert!(load(&path).unwrap() == saved);
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            config
        );
        let mut updated = saved.clone();
        updated.remove(0);
        let Server::Remote { url, .. } = &mut updated[0] else {
            panic!("expected HTTP server")
        };
        *url = "https://example.test/other".into();
        save(&path, &saved, updated.clone()).unwrap();
        assert!(load(&path).unwrap() == updated);
        save(&path, &updated, Vec::new()).unwrap();
        assert!(load(&path).unwrap().is_empty());
    }

    #[test]
    fn save_preserves_the_file_on_invalid_input_or_external_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mcp.json");
        let content =
            br#"{"mcpServers":[{"name":"remote","type":"http","url":"https://example.test/mcp"}]}"#;
        fs::write(&path, content).unwrap();
        let original = load(&path).unwrap();
        let mut invalid = original.clone();
        invalid.extend(original.clone());
        assert!(save(&path, &original, invalid).is_err());
        assert_eq!(fs::read(&path).unwrap(), content);
        assert!(save(&path, &[], Vec::new()).is_err());
        assert_eq!(fs::read(&path).unwrap(), content);
        fs::write(&path, b"incomplete").unwrap();
        assert!(save(&path, &original, Vec::new()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"incomplete");
    }
}
