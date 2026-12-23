use super::chrome::{CONTROL_HEIGHT, TEXT_FIELD_MARGIN, disclosure_chevron, text_field};
#[cfg(windows)]
mod figma;
use super::{
    FormAction, Icon, arguments, choices, delete_buttons, description, executable_field, field,
    form_actions, heading, icon, page_header, primary, profile_row, red_color, section_break,
    section_title, semibold,
};
#[cfg(windows)]
use crate::mcp::oauth;
use crate::{
    locale::tr,
    mcp::{self, OAuth, Server, Setting, Transport},
};
use eframe::egui::{self, Ui};
use std::path::Path;

#[derive(Default)]
pub(super) struct Editor {
    loaded: Option<Result<Vec<Server>, String>>,
    form: Option<Form>,
    notice: Option<Result<(), String>>,
    #[cfg(windows)]
    login: Option<Login>,
    #[cfg(windows)]
    figma: figma::Setup,
}

#[cfg(windows)]
struct Login {
    server: Server,
    attempt: oauth::Attempt,
    browser: Option<url::Url>,
}

#[derive(Default)]
struct Form {
    index: Option<usize>,
    focus_name: bool,
    name: String,
    transport: Option<Transport>,
    command: String,
    args: Vec<String>,
    env: Vec<Setting>,
    url: String,
    headers: Vec<Setting>,
    oauth_enabled: bool,
    oauth: OAuth,
    reveal: bool,
    confirm_delete: bool,
}

impl Form {
    fn edit(index: usize, server: &Server) -> Self {
        let mut form = Self {
            index: Some(index),
            focus_name: true,
            name: server.name().to_owned(),
            ..Self::default()
        };
        match server {
            Server::Stdio {
                command, args, env, ..
            } => {
                form.command.clone_from(command);
                form.args.clone_from(args);
                form.env.clone_from(env);
            }
            Server::Remote {
                transport,
                url,
                headers,
                oauth,
                ..
            } => {
                form.transport = Some(*transport);
                form.url.clone_from(url);
                form.headers.clone_from(headers);
                if let Some(oauth) = oauth {
                    form.oauth_enabled = true;
                    form.oauth.clone_from(oauth);
                }
            }
        }
        form
    }

    fn server(&self) -> Result<Server, String> {
        let pairs = if self.transport.is_some() {
            &self.headers
        } else {
            &self.env
        };
        if pairs.iter().any(|pair| pair.name.trim().is_empty()) {
            return Err(tr(
                "Укажите имя в каждой строке или удалите пустые строки.",
                "Enter a name on every row or remove the empty rows.",
            )
            .into());
        }
        let name = self.name.trim().to_owned();
        Ok(match self.transport {
            None => Server::Stdio {
                name,
                command: self.command.trim().to_owned(),
                args: self.args.clone(),
                env: self.env.clone(),
            },
            Some(transport) => Server::Remote {
                name,
                transport,
                url: self.url.trim().to_owned(),
                headers: self.headers.clone(),
                oauth: (transport == Transport::Http && self.oauth_enabled).then(|| OAuth {
                    client_id: self.oauth.client_id.trim().to_owned(),
                    scopes: self
                        .oauth
                        .scopes
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                }),
            },
        })
    }
}

fn transport_name(transport: Option<Transport>) -> &'static str {
    match transport {
        None => "stdio",
        Some(Transport::Http) => "HTTP",
        Some(Transport::Sse) => tr("SSE (устар.)", "SSE (legacy)"),
    }
}

impl Editor {
    pub(super) fn is_editing(&self) -> bool {
        self.form.is_some()
    }

    pub(super) fn dismiss_confirmation(&mut self) -> bool {
        self.form
            .as_mut()
            .is_some_and(|form| std::mem::take(&mut form.confirm_delete))
    }

    pub(super) fn refresh_on_open(&mut self) {
        self.leave();
        if self.form.is_none() {
            self.loaded = None;
            self.notice = None;
        }
    }

    pub(super) fn leave(&mut self) {
        if let Some(form) = &mut self.form {
            form.reveal = false;
        }
        #[cfg(windows)]
        {
            self.login = None;
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, path: &Path, writable: bool) {
        #[cfg(windows)]
        self.login_progress(ui.ctx(), path);
        let loaded = self.loaded.get_or_insert_with(|| mcp::load(path));
        if let Ok(servers) = loaded
            && let Some(form) = &mut self.form
        {
            match ui
                .add_enabled_ui(writable, |ui| edit(ui, form, servers, path, &self.notice))
                .inner
            {
                EditAction::Continue => {}
                EditAction::Cancel => {
                    self.form = None;
                    self.notice = None;
                }
                EditAction::Save(Ok(updated)) => {
                    #[cfg(windows)]
                    let cleanup = forget_removed_logins(path, servers, &updated);
                    #[cfg(not(windows))]
                    let cleanup = Ok(());
                    *servers = updated;
                    self.form = None;
                    self.notice = Some(cleanup);
                }
                EditAction::Save(Err(error)) => self.notice = Some(Err(error)),
            }
            if let Some(form) = &mut self.form
                && ui.input(|input| !input.focused)
            {
                form.reveal = false;
            }
            return;
        }
        #[cfg(windows)]
        let busy = self.login.is_some();
        #[cfg(not(windows))]
        let busy = false;
        let title = tr("Серверы MCP", "MCP servers");
        let actions = |ui: &mut Ui| {
            let add = primary(
                ui,
                loaded.is_ok() && writable && !busy,
                tr("Добавить сервер", "Add server"),
            );
            if add.clicked() {
                self.form = Some(Form {
                    focus_name: true,
                    ..Default::default()
                });
                self.notice = None;
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(tr("Обновить список", "Reload list")),
                )
                .clicked()
            {
                *loaded = mcp::load(path);
                self.notice = None;
            }
        };
        if ui.available_width() >= 504.0 {
            page_header(ui, title, actions);
        } else {
            heading(ui, title);
            ui.horizontal_wrapped(actions);
        }
        if loaded.as_ref().is_ok_and(|servers| !servers.is_empty()) {
            description(
                ui,
                tr(
                    "Список общий для всех проектов. Изменения применятся при следующем подключении агента.",
                    "All projects share these servers. Changes take effect the next time an agent connects.",
                ),
            );
        }
        ui.add_space(8.0);
        if let Some(notice) = &self.notice {
            match notice {
                Ok(()) => description(ui, tr("Изменения сохранены.", "Changes saved.")),
                Err(error) => {
                    ui.colored_label(red_color(), error);
                }
            }
        }
        #[cfg(windows)]
        if let Some(login) = &self.login {
            ui.label(semibold(login.server.name()));
            description(
                ui,
                if login.browser.is_some() {
                    tr("Ожидаем вход в браузере…", "Waiting for browser sign-in…")
                } else {
                    tr("Получаем настройки OAuth…", "Looking up OAuth settings…")
                },
            );
            let cancel = ui
                .horizontal_wrapped(|ui| {
                    if let Some(url) = &login.browser
                        && ui
                            .button(tr("Открыть браузер снова", "Reopen browser"))
                            .clicked()
                    {
                        open_browser(ui.ctx(), url);
                    }
                    ui.button(tr("Отменить вход", "Cancel sign-in")).clicked()
                })
                .inner;
            if cancel {
                self.login = None;
            }
            section_break(ui);
        }
        match loaded {
            Ok(servers) => {
                if servers.is_empty() {
                    section_title(ui, tr("Серверы ещё не добавлены", "No servers added yet"));
                    description(
                        ui,
                        tr(
                            "Подключите локальную программу или удалённый сервер, чтобы дать агентам доступ к его инструментам во всех проектах.",
                            "Add a local executable or a remote server to make its tools available to agents in all projects.",
                        ),
                    );
                }
                for (index, server) in servers.iter().enumerate() {
                    if index != 0 {
                        ui.separator();
                    }
                    let (transport, endpoint) = match server {
                        Server::Stdio { command, .. } => (
                            None,
                            Path::new(command)
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or(command)
                                .to_owned(),
                        ),
                        Server::Remote { transport, url, .. } => (
                            Some(*transport),
                            url::Url::parse(url)
                                .expect("validated MCP URL")
                                .origin()
                                .ascii_serialization(),
                        ),
                    };
                    ui.push_id(("mcp-server", index), |ui| {
                        let detail = format!("{} · {endpoint}", transport_name(transport));
                        if profile_row(ui, server.name(), &detail, writable && !busy) {
                            self.form = Some(Form::edit(index, server));
                            self.notice = None;
                        }
                        #[cfg(windows)]
                        if let Some((url, options)) = server.oauth() {
                            let status = oauth::has_login(path, server.name(), url, options);
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let signed_in = match status {
                                    Ok(signed_in) => signed_in,
                                    Err(error) => {
                                        ui.colored_label(red_color(), error);
                                        return;
                                    }
                                };
                                description(
                                    ui,
                                    if signed_in {
                                        tr("OAuth · Вход сохранён", "OAuth · Sign-in saved")
                                    } else {
                                        tr("OAuth · Требуется вход", "OAuth · Sign-in required")
                                    },
                                );
                                let sign_in = if signed_in {
                                    tr("Войти заново", "Sign in again")
                                } else {
                                    tr("Войти через браузер", "Sign in with browser")
                                };
                                if ui
                                    .add_enabled(writable && !busy, egui::Button::new(sign_in))
                                    .clicked()
                                {
                                    self.notice = None;
                                    match oauth::start(
                                        url.to_owned(),
                                        options.clone(),
                                        ui.ctx().clone(),
                                    ) {
                                        Ok(attempt) => {
                                            self.login = Some(Login {
                                                server: server.clone(),
                                                attempt,
                                                browser: None,
                                            })
                                        }
                                        Err(error) => self.notice = Some(Err(error)),
                                    }
                                }
                                if signed_in
                                    && ui
                                        .add_enabled(
                                            writable && !busy,
                                            egui::Button::new(tr("Выйти", "Sign out")),
                                        )
                                        .clicked()
                                {
                                    self.notice =
                                        Some(oauth::sign_out(path, server.name(), url, options));
                                    ui.ctx().request_repaint();
                                }
                            });
                        }
                        #[cfg(not(windows))]
                        if server.oauth().is_some() {
                            description(
                                ui,
                                tr(
                                    "OAuth доступен только на Windows.",
                                    "OAuth is only available on Windows.",
                                ),
                            );
                        }
                    });
                }
            }
            Err(error) => {
                ui.colored_label(red_color(), error.as_str());
                description(
                    ui,
                    tr(
                        "Исправьте mcp.json и нажмите «Обновить список». Aero не перезаписывает файл с ошибкой.",
                        "Fix mcp.json, then select Reload list. Aero will not overwrite a file with errors.",
                    ),
                );
            }
        }
        #[cfg(windows)]
        if writable {
            section_break(ui);
            self.figma.show(ui);
        }
        section_break(ui);
        egui::CollapsingHeader::new(tr("Файл конфигурации", "Configuration file"))
            .icon(disclosure_chevron)
            .id_salt(("mcp-config", loaded.is_err()))
            .default_open(loaded.is_err())
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(path.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                if ui.button(tr("Копировать путь", "Copy path")).clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                }
            });
    }

    #[cfg(windows)]
    fn login_progress(&mut self, ctx: &egui::Context, path: &Path) {
        let Some(login) = &mut self.login else { return };
        let result = match login.attempt.progress.try_recv() {
            Ok(oauth::Progress::Browser(url)) => {
                open_browser(ctx, &url);
                login.browser = Some(url);
                ctx.request_repaint();
                return;
            }
            Ok(oauth::Progress::Done(result)) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(tr(
                "Вход в MCP прерван. Попробуйте ещё раз.",
                "MCP sign-in was interrupted. Try again.",
            )
            .into()),
        };
        self.notice = Some(result.and_then(|credential| {
            let (url, options) = login.server.oauth().expect("OAuth login server");
            let name = login.server.name();
            if !mcp::load(path)?
                .iter()
                .any(|server| server.name() == name && server.oauth() == Some((url, options)))
            {
                self.loaded = None;
                return Err(tr(
                    "Сервер изменился во время входа. Повторите вход с новыми настройками.",
                    "The server changed during sign-in. Sign in again with the updated settings.",
                )
                .into());
            }
            oauth::store(path, name, url, options, &credential)
        }));
        self.login = None;
    }
}

#[cfg(windows)]
fn open_browser(ctx: &egui::Context, url: &url::Url) {
    ctx.open_url(egui::OpenUrl::new_tab(url.as_str()));
}

#[cfg(windows)]
fn forget_removed_logins(path: &Path, before: &[Server], after: &[Server]) -> Result<(), String> {
    for server in before {
        if let Some((url, options)) = server.oauth()
            && !after
                .iter()
                .any(|new| new.name() == server.name() && new.oauth() == Some((url, options)))
        {
            oauth::sign_out(path, server.name(), url, options).map_err(|error| {
                format!(
                    "{} {error}",
                    tr(
                        "Конфигурация сохранена, но прежний вход не удалён.",
                        "Configuration saved, but the previous sign-in could not be removed."
                    )
                )
            })?;
        }
    }
    Ok(())
}

enum EditAction {
    Continue,
    Cancel,
    Save(Result<Vec<Server>, String>),
}

fn edit(
    ui: &mut Ui,
    form: &mut Form,
    servers: &[Server],
    path: &Path,
    notice: &Option<Result<(), String>>,
) -> EditAction {
    let mut action = EditAction::Continue;
    if form.confirm_delete
        && let Some(index) = form.index
    {
        heading(ui, tr("Удалить сервер?", "Delete server?"));
        ui.label(servers[index].name());
        description(
            ui,
            tr(
                "Этот сервер не будет передаваться агентам при новых подключениях.",
                "This server will no longer be sent to agents on new connections.",
            ),
        );
        if let Some(Err(error)) = notice {
            ui.colored_label(red_color(), error);
        }
        match delete_buttons(ui, true, tr("Удалить сервер", "Delete server")) {
            Some(true) => {
                let mut updated = servers.to_vec();
                updated.remove(index);
                action = EditAction::Save(mcp::save(path, servers, updated));
            }
            Some(false) => form.confirm_delete = false,
            None => {}
        }
    } else {
        let title = if form.index.is_some() {
            tr("Редактировать сервер", "Edit server")
        } else {
            tr("Новый сервер", "New server")
        };
        heading(ui, title);
        ui.add_space(8.0);
        ui.label(semibold(tr("Подключение", "Connection")));
        if choices(
            ui,
            &mut form.transport,
            &[
                (None, tr("Локально (stdio)", "Local (stdio)")),
                (Some(Transport::Http), tr("Удалённый HTTP", "Remote HTTP")),
                (Some(Transport::Sse), tr("SSE (устар.)", "SSE (legacy)")),
            ],
        ) {
            form.reveal = false;
        }
        ui.add_space(4.0);
        let name = field(ui, tr("Название", "Name"), &mut form.name, "local-tools");
        if std::mem::take(&mut form.focus_name) {
            name.request_focus();
        }

        if form.transport.is_none() {
            executable_field(
                ui,
                tr("Абсолютный путь к программе", "Absolute executable path"),
                &mut form.command,
                r"C:\Tools\mcp-server.exe",
            );
            ui.add_space(6.0);
            egui::CollapsingHeader::new(tr("Параметры запуска", "Launch options"))
                .icon(disclosure_chevron)
                .default_open(!form.args.is_empty() || !form.env.is_empty())
                .show(ui, |ui| {
                    arguments(ui, &mut form.args);
                    ui.add_space(6.0);
                    ui.label(semibold(tr(
                        "Переменные окружения",
                        "Environment variables",
                    )));
                    settings_pairs(ui, &mut form.env, &mut form.reveal);
                    plain_text_warning(ui);
                });
        } else {
            field(
                ui,
                tr("URL сервера", "Server URL"),
                &mut form.url,
                "https://example.com/mcp",
            );
            ui.add_space(6.0);
            if form.transport == Some(Transport::Http) {
                ui.add_enabled_ui(cfg!(windows), |ui| {
                    ui.checkbox(
                        &mut form.oauth_enabled,
                        tr("Вход через браузер (OAuth)", "Sign in with browser (OAuth)"),
                    );
                    if form.oauth_enabled {
                        egui::CollapsingHeader::new(tr("Параметры OAuth", "OAuth options"))
                            .icon(disclosure_chevron)
                            .default_open(
                                !form.oauth.client_id.is_empty() || !form.oauth.scopes.is_empty(),
                            )
                            .show(ui, |ui| {
                                field(
                                    ui,
                                    tr("Client ID", "Client ID"),
                                    &mut form.oauth.client_id,
                                    tr("Автоматическая регистрация", "Automatic registration"),
                                );
                                field(
                                    ui,
                                    tr("Разрешения (scopes)", "Scopes"),
                                    &mut form.oauth.scopes,
                                    tr("Запрашиваемые сервером", "As requested by server"),
                                );
                            });
                    }
                });
            }
            egui::CollapsingHeader::new(tr("Заголовки запроса", "Request headers"))
                .icon(disclosure_chevron)
                .default_open(!form.headers.is_empty())
                .show(ui, |ui| {
                    settings_pairs(ui, &mut form.headers, &mut form.reveal);
                    plain_text_warning(ui);
                });
        }
        section_break(ui);
        if let Some(Err(error)) = notice {
            ui.colored_label(red_color(), error);
        }
        let endpoint = if form.transport.is_none() {
            &form.command
        } else {
            &form.url
        };
        let valid = !form.name.trim().is_empty() && !endpoint.trim().is_empty();
        match form_actions(
            ui,
            tr("Сохранить сервер", "Save server"),
            valid,
            form.index.is_some(),
            if form.transport.is_none() {
                tr(
                    "Укажите название и путь к программе.",
                    "Enter a name and an executable path.",
                )
            } else {
                tr(
                    "Укажите название и URL сервера.",
                    "Enter a name and a server URL.",
                )
            },
        ) {
            FormAction::Save => {
                action = EditAction::Save(form.server().and_then(|server| {
                    let mut updated = servers.to_vec();
                    match form.index {
                        Some(index) => updated[index] = server,
                        None => updated.push(server),
                    }
                    mcp::save(path, servers, updated)
                }));
            }
            FormAction::Cancel => action = EditAction::Cancel,
            FormAction::Delete => form.confirm_delete = true,
            FormAction::None => {}
        }
    }
    action
}

fn plain_text_warning(ui: &mut Ui) {
    description(
        ui,
        tr(
            "Эти параметры хранятся в mcp.json открытым текстом и передаются агенту. Не добавляйте секреты.",
            "These settings are stored in plain text in mcp.json and sent to the agent. Do not enter secrets.",
        ),
    );
}

fn settings_pairs(ui: &mut Ui, pairs: &mut Vec<Setting>, reveal: &mut bool) {
    let mut remove = None;
    let id = ui.id().with("mcp-pairs");
    for (index, pair) in pairs.iter_mut().enumerate() {
        ui.push_id(("mcp-pair", index), |ui| {
            ui.horizontal(|ui| {
                let width =
                    ui.available_width() - 2.0 * ui.spacing().item_spacing.x - CONTROL_HEIGHT;
                let padding = TEXT_FIELD_MARGIN.sum().x;
                ui.add(
                    text_field(&mut pair.name)
                        .id(id.with(index))
                        .desired_width(width * 0.4 - padding)
                        .hint_text(tr("Имя", "Name")),
                );
                ui.add(
                    text_field(&mut pair.value)
                        .desired_width(width * 0.6 - padding)
                        .hint_text(tr("Значение", "Value"))
                        .password(!*reveal),
                );
                if icon(
                    ui,
                    Icon::Close,
                    tr("Удалить строку", "Remove row"),
                    CONTROL_HEIGHT,
                )
                .clicked()
                {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        pairs.remove(index);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Добавить строку", "Add row")).clicked() {
            ui.memory_mut(|m| m.request_focus(id.with(pairs.len())));
            pairs.push(Setting::default());
        }
        if !pairs.is_empty() {
            ui.checkbox(reveal, tr("Показать значения", "Show values"));
        } else {
            *reveal = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
    };

    #[test]
    fn editor_adds_and_deletes_servers_from_a_narrow_window() {
        let ctx = Context::default();
        super::super::chrome::fonts(&ctx);
        super::super::chrome::theme(&ctx);
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("mcp.json");
        let size = vec2(410.0, 620.0);
        let mut editor = Editor::default();
        let render = |editor: &mut Editor, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        editor.show(ui, &path, true);
                    });
                },
            )
        };
        let control = |editor: &mut Editor, label| {
            let output: FullOutput = render(editor, Vec::new());
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        let rect = text.galley.rect.translate(text.pos.to_vec2());
                        assert!(
                            clipped.clip_rect.contains_rect(rect),
                            "{label} is clipped: {rect:?} outside {:?}",
                            clipped.clip_rect
                        );
                        Some(rect.center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| {
                    let visible: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            Shape::Text(text) => Some(text.galley.text()),
                            _ => None,
                        })
                        .collect();
                    panic!("missing control: {label}; visible text: {visible:?}")
                })
        };
        let click = |editor: &mut Editor, label| {
            let pos = control(editor, label);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            render(editor, vec![Event::PointerMoved(pos), button(true)]);
            render(editor, vec![button(false)]);
            render(editor, Vec::new());
        };

        #[cfg(windows)]
        control(&mut editor, tr("Подключить Figma", "Connect Figma"));
        click(&mut editor, tr("Добавить сервер", "Add server"));
        click(&mut editor, "local-tools");
        render(&mut editor, vec![Event::Text("local-tools".into())]);
        click(&mut editor, r"C:\Tools\mcp-server.exe");
        let command = temp.path().join("mcp.exe");
        render(
            &mut editor,
            vec![Event::Text(command.to_string_lossy().into_owned())],
        );
        click(&mut editor, tr("Сохранить сервер", "Save server"));

        let saved = mcp::load(&path).unwrap();
        assert!(
            matches!(&saved[..], [Server::Stdio { name, command: saved_command, .. }]
                            if name == "local-tools" && Path::new(saved_command) == command)
        );

        click(&mut editor, tr("Изменить", "Edit"));
        click(&mut editor, tr("Удалить…", "Delete…"));
        assert_eq!(mcp::load(&path).unwrap().len(), 1);
        click(&mut editor, tr("Удалить сервер", "Delete server"));
        assert!(mcp::load(&path).unwrap().is_empty());

        #[cfg(windows)]
        {
            click(&mut editor, tr("Добавить сервер", "Add server"));
            click(&mut editor, tr("Удалённый HTTP", "Remote HTTP"));
            click(&mut editor, "local-tools");
            render(&mut editor, vec![Event::Text("workspace-tools".into())]);
            click(&mut editor, "https://example.com/mcp");
            render(
                &mut editor,
                vec![Event::Text("https://example.test/mcp".into())],
            );
            click(
                &mut editor,
                tr("Вход через браузер (OAuth)", "Sign in with browser (OAuth)"),
            );
            click(&mut editor, tr("Сохранить сервер", "Save server"));
            let saved = mcp::load(&path).unwrap();
            assert!(matches!(&saved[..], [server] if server.oauth().is_some()));
            control(
                &mut editor,
                tr("Войти через браузер", "Sign in with browser"),
            );
        }

        std::fs::write(&path, "{").unwrap();
        click(&mut editor, tr("Обновить список", "Reload list"));
        assert!(matches!(editor.loaded, Some(Err(_))));
        click(&mut editor, tr("Добавить сервер", "Add server"));
        assert!(!editor.is_editing());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");

        std::fs::write(
            &path,
            r#"{"mcpServers":[{"name":"external-tools","type":"http","url":"https://example.test/mcp"}]}"#,
        )
        .unwrap();
        click(&mut editor, tr("Обновить список", "Reload list"));
        control(&mut editor, "external-tools");
    }
}
