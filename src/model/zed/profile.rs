use super::{Import, ReadResult, Source, agent_for, entries, regular, write_copy};
use crate::{
    locale::tr,
    mcp::{self, Server, Transport},
    model::{Agent, State, Theme, parse_accent, presets},
    process, skills,
};
use serde_json::Value;
use std::{fs, path::Path};
use uuid::Uuid;

fn copy(source: &Path, target: &Path) -> ReadResult<bool> {
    let Some(metadata) = regular(source)? else {
        return Ok(false);
    };
    if regular(target)?.is_some() {
        return Ok(false);
    }
    if metadata.is_file() {
        return Ok(write_copy(target, &fs::read(source)?)?);
    }
    let parent = target.parent().unwrap();
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(parent)?;
    skills::copy_directory(source, stage.path())?;
    fs::rename(stage.path(), target)?;
    Ok(true)
}

fn settings(path: &Path) -> ReadResult<Option<Value>> {
    if regular(path)?.is_none() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json_lenient::from_str(text.trim_start_matches('\u{feff}'))?;
    if !value.is_object() {
        return Err(tr(
            "Ожидался объект настроек Zed.",
            "Expected a Zed settings object.",
        )
        .into());
    }
    Ok(Some(value))
}

fn theme_accent(style: &Value) -> Option<[u8; 3]> {
    ["text.accent", "icon.accent"].iter().find_map(|key| {
        let hex = style[*key].as_str()?.trim().strip_prefix('#')?;
        // Zed uses #RRGGBBAA; Aero stores opaque RGB.
        if hex.len() == 8 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            parse_accent(&hex[..6])
        } else {
            parse_accent(hex)
        }
    })
}

fn theme_definition(source: &Source, name: &str, extensions: bool) -> ReadResult<Option<Value>> {
    let mut folders = vec![source.config.join("themes")];
    if extensions {
        let installed = source.data.join("extensions").join("installed");
        for extension in entries(&installed)? {
            if regular(&extension)?.is_some_and(|meta| meta.is_dir()) {
                folders.push(extension.join("themes"));
            }
        }
    }
    for folder in folders {
        for file in entries(&folder)? {
            if file.extension().is_some_and(|ext| ext == "json")
                && let Some(family) = settings(&file)?
                && let Some(theme) = family["themes"]
                    .as_array()
                    .and_then(|themes| themes.iter().find(|theme| theme["name"] == name))
            {
                return Ok(Some(theme.clone()));
            }
        }
    }
    Ok(None)
}

fn has_private_fields(config: &Value) -> bool {
    ["env", "headers", "api_key", "apiKey", "token"]
        .iter()
        .any(|key| {
            let value = &config[key];
            !value.is_null() && !value.as_object().is_some_and(|map| map.is_empty())
        })
}

fn command(config: &Value) -> ReadResult<(String, Vec<String>)> {
    let (program, options) = if let Some(program) = config["command"].as_str() {
        (program, config)
    } else {
        let command = &config["command"];
        (command["path"].as_str().unwrap_or_default(), command)
    };
    if program.trim().is_empty() || has_private_fields(config) || has_private_fields(options) {
        return Err(tr(
            "Укажите команду и параметры подключения вручную.",
            "Configure the command and connection details manually.",
        )
        .into());
    }
    let args = match options.get("args") {
        Some(value) => serde_json::from_value(value.clone())?,
        None => Vec::new(),
    };
    Ok((program.to_owned(), args))
}

fn server(name: &str, config: &Value) -> ReadResult<Server> {
    let server = if let Some(url) = config["url"].as_str() {
        if has_private_fields(config) || url.contains('?') {
            return Err(tr(
                "Настройте URL и заголовки вручную.",
                "Configure the URL and headers manually.",
            )
            .into());
        }
        Server::Remote {
            name: name.into(),
            url: url.into(),
            transport: if config["type"] == "sse" {
                Transport::Sse
            } else {
                Transport::Http
            },
            headers: Vec::new(),
            oauth: None,
        }
    } else {
        let (mut program, mut args) = command(config)?;
        if !Path::new(&program).is_absolute() {
            let resolved = process::command(&program)?;
            program = resolved.get_program().to_string_lossy().into_owned();
            args.splice(
                0..0,
                resolved
                    .get_args()
                    .map(|arg| arg.to_string_lossy().into_owned()),
            );
        }
        Server::Stdio {
            name: name.into(),
            command: program,
            args,
            env: Vec::new(),
        }
    };
    mcp::validate(std::slice::from_ref(&server))?;
    Ok(server)
}

impl Import {
    pub(super) fn extensions(&mut self, source: &Source, archive: &Path) {
        let root = source.data.join("extensions");
        let target = archive.join("extensions");
        let installed = root.join("installed");
        match entries(&installed) {
            Ok(paths) => {
                for path in paths {
                    let dest = target.join("installed").join(path.file_name().unwrap());
                    match copy(&path, &dest) {
                        Ok(true) => self.report.extensions += 1,
                        Ok(false) => self.report.existing += 1,
                        Err(error) => self.report.error(&path, error),
                    }
                }
            }
            Err(error) => self.report.error(&installed, error),
        }
        let index = root.join("index.json");
        if let Err(error) = copy(&index, &target.join("index.json")) {
            self.report.error(&index, error);
        }
    }

    pub(super) fn skills(&mut self, source: &Source, target: &Path) {
        let mut roots = vec![source.config.join("skills")];
        if source.data != source.config {
            roots.push(source.data.join("skills"));
        }
        roots.extend(source.shared_skills.iter().cloned());
        for root in roots {
            match regular(&root).and_then(|_| skills::list(&root)) {
                Ok(Some(skills)) => {
                    for skill in skills {
                        let folder = skill.path.parent().unwrap();
                        if target.join(&skill.name).exists() {
                            self.report.existing += 1;
                        } else {
                            match skills::install(target, folder, false) {
                                Ok(()) => self.report.skills += 1,
                                Err(error) => self.report.error(folder, error),
                            }
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => self.report.error(&root, error),
            }
        }
    }

    pub(super) fn settings(
        &mut self,
        source: &Source,
        destination: &Path,
        selection: super::Selection,
        state: &State,
    ) {
        if selection.preferences {
            let archive = destination.join("zed");
            for name in [
                "keymap.json",
                "tasks.json",
                "debug.json",
                "AGENTS.md",
                "themes",
                "snippets",
                "prompts",
            ] {
                let from = if name == "prompts" && source.data.join(name).exists() {
                    source.data.join(name)
                } else {
                    source.config.join(name)
                };
                match copy(&from, &archive.join("config").join(name)) {
                    Ok(true) => self.report.files += 1,
                    Ok(false) => {}
                    Err(error) => self.report.error(&from, error),
                }
            }
        }
        let path = source.config.join("settings.json");
        let value = match settings(&path) {
            Ok(Some(value)) => value,
            Ok(None) => return,
            Err(error) => return self.report.error(&path, error),
        };
        if selection.preferences {
            let theme = &value["theme"];
            let mode = match theme["mode"].as_str() {
                Some("system") if state.settings.theme == Theme::Light => "light",
                Some("system") => "dark",
                Some(mode) => mode,
                None => "",
            };
            let name = theme
                .as_str()
                .or_else(|| theme[mode].as_str())
                .unwrap_or_default();
            let mut appearance = if mode.is_empty() { name } else { mode }.to_ascii_lowercase();
            if !name.is_empty() {
                match theme_definition(source, name, selection.extensions) {
                    Ok(Some(theme)) => {
                        if let Some(base) = theme["appearance"].as_str() {
                            appearance = base.to_ascii_lowercase();
                        }
                        self.accent = theme_accent(&theme["style"]);
                    }
                    Ok(None) => {}
                    Err(error) => self.report.error(&path, error),
                }
            }
            self.accent = theme_accent(&value["experimental.theme_overrides"]).or(self.accent);
            self.theme = if appearance.contains("light") {
                Some(Theme::Light)
            } else if appearance.contains("black") {
                Some(Theme::Black)
            } else if appearance.contains("dark") {
                Some(Theme::Dark)
            } else {
                None
            };
            self.reply_size = [
                "agent_ui_font_size",
                "agent_buffer_font_size",
                "ui_font_size",
                "buffer_font_size",
            ]
            .iter()
            .find_map(|key| value[*key].as_f64())
            .map(|size| size.clamp(13.0, 24.0) as f32);
            let model = &value["agent"]["default_model"];
            if let Some(agent) = model["provider"].as_str().and_then(agent_for)
                && let Some(id) = model["model"].as_str().filter(|s| !s.is_empty())
            {
                self.default_model = Some((agent, id.into()));
            }
            self.report.preferences = self.theme.is_some()
                || self.accent.is_some()
                || self.reply_size.is_some()
                || self.default_model.is_some();
        }
        if !selection.connections {
            return;
        }
        self.profiles.extend(
            state
                .agents
                .iter()
                .map(|agent| (agent.name.to_ascii_lowercase(), agent.clone())),
        );
        if let Some(agents) = value["agent_servers"].as_object() {
            let builtins = presets();
            for (name, config) in agents {
                if config["enabled"] == false
                    || (config["command"].is_null() && agent_for(name).is_some())
                {
                    continue;
                }
                let (program, args) = match command(config) {
                    Ok(parts) => parts,
                    Err(error) => {
                        self.report.issues.push(format!("{name}: {error}"));
                        continue;
                    }
                };
                let existing = state
                    .agents
                    .iter()
                    .chain(&builtins)
                    .chain(&self.agents)
                    .find(|agent| {
                        agent.name.eq_ignore_ascii_case(name)
                            || (agent.program == program && agent.args == args)
                    });
                let agent = if let Some(existing) = existing {
                    self.report.existing += 1;
                    existing.clone()
                } else {
                    let agent = Agent {
                        id: Uuid::new_v4().to_string(),
                        name: name.clone(),
                        program,
                        args,
                    };
                    self.agents.push(agent.clone());
                    agent
                };
                self.profiles.insert(name.to_ascii_lowercase(), agent);
            }
        }
        let Some(servers) = value["context_servers"].as_object() else {
            return;
        };
        let path = destination.join("mcp.json");
        let previous = match mcp::load(&path) {
            Ok(servers) => servers,
            Err(error) => return self.report.issues.push(error),
        };
        let mut next = previous.clone();
        for (name, config) in servers {
            if config["enabled"] == false {
                continue;
            }
            if next
                .iter()
                .any(|existing| existing.name().trim() == name.trim())
            {
                self.report.existing += 1;
                continue;
            }
            match server(name, config) {
                Ok(server) => next.push(server),
                Err(error) => self.report.issues.push(format!("{name}: {error}")),
            }
        }
        if next.len() > previous.len() {
            match mcp::save(&path, &previous, next) {
                Ok(saved) => self.report.servers = saved.len() - previous.len(),
                Err(error) => self.report.issues.push(error),
            }
        }
    }
}
