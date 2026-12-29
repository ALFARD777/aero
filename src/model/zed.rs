mod history;
mod messages;
mod profile;

use super::{Agent, Chat, Project, State, Theme, presets};
use crate::{locale::tr, skills};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

type ReadResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone)]
pub struct Source {
    pub data: PathBuf,
    pub config: PathBuf,
    pub shared_skills: Option<PathBuf>,
}

impl Source {
    pub fn standard() -> Option<Self> {
        let dirs = directories::BaseDirs::new()?;
        let name = if cfg!(any(windows, target_os = "macos")) {
            "Zed"
        } else {
            "zed"
        };
        Some(Self {
            data: dirs.data_local_dir().join(name),
            config: if cfg!(target_os = "macos") {
                dirs.home_dir().join(".config").join("zed")
            } else {
                dirs.config_dir().join(name)
            },
            shared_skills: Some(dirs.home_dir().join(".agents").join("skills")),
        })
    }

    pub fn from_folder(data: PathBuf) -> Self {
        if let Some(standard) = Self::standard()
            && (data == standard.data || data == standard.config)
        {
            return standard;
        }
        let config = data.join("config");
        Self {
            config: if config.is_dir() {
                config
            } else {
                data.clone()
            },
            data,
            shared_skills: None,
        }
    }

    pub fn available(&self) -> bool {
        [
            "threads",
            "threads.db",
            "conversations",
            "extensions",
            "db",
            "prompts",
            "skills",
        ]
        .iter()
        .any(|name| self.data.join(name).exists())
            || [
                "settings.json",
                "keymap.json",
                "tasks.json",
                "debug.json",
                "themes",
                "snippets",
                "prompts",
                "skills",
                "conversations",
            ]
            .iter()
            .any(|name| self.config.join(name).exists())
    }
}

#[derive(Clone, Copy)]
pub struct Selection {
    pub chats: bool,
    pub extensions: bool,
    pub preferences: bool,
    pub skills: bool,
    pub connections: bool,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            chats: true,
            extensions: true,
            preferences: false,
            skills: false,
            connections: false,
        }
    }
}

#[derive(Default)]
pub struct Report {
    pub chats: usize,
    pub external: usize,
    pub projects: usize,
    pub extensions: usize,
    pub files: usize,
    pub preferences: bool,
    pub skills: usize,
    pub agents: usize,
    pub servers: usize,
    pub existing: usize,
    pub issues: Vec<String>,
}

impl Report {
    fn error(&mut self, path: &Path, error: impl std::fmt::Display) {
        self.issues.push(format!("{}: {error}", path.display()));
    }
}

#[derive(Default)]
pub struct Import {
    report: Report,
    ids: HashSet<Uuid>,
    chats: Vec<(Option<PathBuf>, Chat)>,
    recent: Vec<PathBuf>,
    agents: Vec<Agent>,
    profiles: HashMap<String, Agent>,
    theme: Option<Theme>,
    accent: Option<[u8; 3]>,
    reply_size: Option<f32>,
    default_model: Option<(Agent, String)>,
}

impl Import {
    pub fn read(
        source: &Source,
        destination: &Path,
        selection: Selection,
        state: &State,
    ) -> Result<Self, String> {
        if !source.available() {
            return Err(tr(
                "В этой папке нет данных Zed. Выберите папку Zed.",
                "No Zed data found here. Choose the Zed folder.",
            )
            .into());
        }
        let target = dunce::canonicalize(destination).map_err(|error| error.to_string())?;
        for path in [&source.data, &source.config] {
            if path.exists() {
                let path = dunce::canonicalize(path).map_err(|error| error.to_string())?;
                if target.starts_with(&path) || path.starts_with(&target) {
                    return Err(tr(
                        "Выберите папку Zed за пределами хранилища Aero.",
                        "Choose a Zed folder outside Aero’s data directory.",
                    )
                    .into());
                }
            }
        }
        let mut import = Self::default();
        let archive = target.join("zed");
        if selection.extensions {
            import.extensions(source, &archive);
        }
        if selection.preferences || selection.connections {
            import.settings(source, &target, selection, state);
        }
        if selection.chats {
            import.ids = state
                .chat_groups()
                .chain(&state.closed_projects)
                .flat_map(|group| group.chats.iter().map(|chat| chat.id))
                .collect();
            import.read_history(source, &archive);
        }
        if selection.skills {
            import.skills(source, &target.join("skills"));
        }
        Ok(import)
    }

    pub fn apply(mut self, state: &mut State) -> Report {
        if let Some(theme) = self.theme {
            state.settings.theme = theme;
        }
        if let Some(accent) = self.accent {
            state.settings.accent = accent;
        }
        if let Some(size) = self.reply_size {
            state.settings.reply_size = size;
        }
        if let Some((agent, model)) = self.default_model {
            state.last_agent = Some(agent.id);
            state.last_agent_config = super::SessionConfig {
                model: Some(model),
                ..Default::default()
            };
        }
        self.report.agents = self.agents.len();
        state.agents.extend(self.agents);
        self.chats
            .sort_by_key(|(_, chat)| std::cmp::Reverse(chat.updated));
        for (path, chat) in self.chats {
            let project = if let Some(path) = path {
                match find_project(state, &path) {
                    Some(group) => group,
                    None => {
                        self.report.projects += 1;
                        state.projects.push(Project::new(path));
                        state.projects.last_mut().unwrap()
                    }
                }
            } else {
                if state.standalone.is_none() {
                    state.standalone = Project::standalone();
                }
                let Some(group) = state.standalone.as_mut() else {
                    self.report.issues.push(
                        tr(
                            "Домашняя папка для чатов без проекта недоступна.",
                            "The home folder for chats without a project is unavailable.",
                        )
                        .into(),
                    );
                    continue;
                };
                group
            };
            if chat.import_history {
                self.report.external += 1;
            } else {
                self.report.chats += 1;
            }
            project.chats.push(chat);
        }
        for path in self.recent {
            if find_project(state, &path).is_none() {
                state.closed_projects.push(Project::new(path));
                self.report.projects += 1;
            }
        }
        self.report
    }
}

fn find_project<'a>(state: &'a mut State, path: &Path) -> Option<&'a mut Project> {
    state
        .projects
        .iter_mut()
        .chain(&mut state.closed_projects)
        .find(|group| group.path == path)
}

fn agent_for(id: &str) -> Option<Agent> {
    let id = match id.to_ascii_lowercase().as_str() {
        "codex" | "codex-acp" | "openai" | "openai codex" => "codex",
        "copilot" | "copilot_chat" | "github-copilot" | "github copilot" => "copilot",
        "claude" | "claude-acp" | "claude-code" | "claude code" | "claude-agent-acp"
        | "anthropic" => "claude",
        "cursor" | "cursor-agent" => "cursor",
        _ => return None,
    };
    presets().into_iter().find(|agent| agent.id == id)
}

fn regular(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !skills::is_link(&meta) && (meta.is_dir() || meta.is_file()) => Ok(Some(meta)),
        Ok(_) => Err(io::Error::other(tr(
            "Ссылки и специальные файлы не переносятся.",
            "Links and special files are not imported.",
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn entries(path: &Path) -> io::Result<Vec<PathBuf>> {
    if regular(path)?.is_none() {
        return Ok(Vec::new());
    }
    let mut paths = fs::read_dir(path)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

fn write_copy(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    if regular(path)?.is_some() {
        return Ok(false);
    }
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist_noclobber(path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mcp,
        model::{Item, Role, Store, ToolContent},
    };
    use rusqlite::{Connection, params};
    use serde_json::json;

    #[test]
    fn imports_real_thread_layouts_and_sidebar_without_replacing_aero_history() {
        let temp = tempfile::tempdir().unwrap();
        let zed = temp.path().join("Zed");
        let threads = zed.join("threads");
        let channel = zed.join("db").join("0-stable");
        let folder = temp.path().join("project");
        let recent = temp.path().join("other");
        for dir in [&threads, &channel, &folder, &recent] {
            fs::create_dir_all(dir).unwrap();
        }
        let folder = dunce::canonicalize(folder).unwrap();
        let recent = dunce::canonicalize(recent).unwrap();
        let store = Store::open(&temp.path().join("Aero")).unwrap();
        let mut state = State::default();
        let mut project = Project::new(folder.clone());
        let existing = state.new_project_chat();
        let selected = existing.id;
        project.chats.push(existing);
        state.projects.push(project);
        state.selected = Some(selected);

        let db_path = threads.join("threads.db");
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch(
            "CREATE TABLE threads(id TEXT PRIMARY KEY, summary TEXT, updated_at TEXT,
            data_type TEXT, data BLOB, folder_paths TEXT, folder_paths_order TEXT);",
        )
        .unwrap();
        let reply = "Ответ 🦀\n".repeat(6000);
        let thread = json!({
            "version":"0.3.0", "title":"Old", "model":{"provider":"anthropic","model":"some-model"},
            "draft_prompt":[{"type":"text","text":"draft"}],
            "request_token_usage":{"1":{"input_tokens":42}},
            "cumulative_token_usage":{"input_tokens":42,"output_tokens":6,"cache_read_input_tokens":5},
            "messages":[
                {"User":{"id":"1","content":[{"Text":"Fix 🦀"},{"Mention":{
                    "uri":{"File":{"abs_path":"notes.txt"}},"content":"details"
                }}]}},
                {"Agent":{"content":[{"Thinking":{"text":"private"}},{"ToolUse":{"id":"a","name":"read_file","input":{}}},
                    {"Text":reply}],"tool_results":{"a":{"content":[{"Text":"read result"}],"is_error":false}}}}
            ]
        });
        let compressed = zstd::encode_all(thread.to_string().as_bytes(), 3).unwrap();
        db.execute(
            "INSERT INTO threads VALUES (?1,'Old','2024-01-01T00:00:00Z','zstd',?2,?3,'1,0')",
            params![
                "opaque:id",
                compressed,
                format!("{}\n{}", recent.display(), folder.display())
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES ('bad','Bad',NULL,'zstd',?1,NULL,NULL)",
            [b"broken"],
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES ('old','Legacy',NULL,'json',?1,NULL,NULL)",
            [
                json!({"messages":[{"role":"user","segments":[{"type":"text","text":"Question"}]},
                {"role":"assistant","segments":[{"type":"text","text":"Answer"}]}]})
                .to_string(),
            ],
        )
        .unwrap();
        drop(db);
        let original = fs::read(&db_path).unwrap();
        let sidebar = Connection::open(channel.join("db.sqlite")).unwrap();
        sidebar.execute_batch("CREATE TABLE sidebar_threads(session_id TEXT, agent_id TEXT, title_override TEXT, archived INTEGER, folder_paths TEXT);
            INSERT INTO sidebar_threads VALUES ('opaque:id','Zed Agent','Renamed',1,NULL);
            INSERT INTO sidebar_threads VALUES ('other','codex-acp','External',0,NULL);
            CREATE TABLE workspaces(paths TEXT);").unwrap();
        sidebar
            .execute(
                "INSERT INTO workspaces VALUES (?1)",
                [recent.to_str().unwrap()],
            )
            .unwrap();
        drop(sidebar);

        let source = Source::from_folder(zed);
        let import = |state: &mut State| {
            Import::read(&source, store.directory(), Selection::default(), state)
                .unwrap()
                .apply(state)
        };
        let report = import(&mut state);
        assert_eq!((report.chats, report.external, report.projects), (2, 1, 1));
        assert_eq!(report.issues.len(), 1, "{:?}", report.issues);
        assert!(report.issues[0].contains("bad"));
        assert_eq!(fs::read(db_path).unwrap(), original);
        assert_eq!(state.closed_projects[0].path, recent);
        assert_eq!(state.selected, Some(selected));
        assert_eq!(state.projects.len(), 1);
        let chat = &state.projects[0].chats[1];
        assert!(chat.archived && chat.session.is_none() && !chat.import_history);
        assert_eq!(chat.title, "Renamed");
        assert_eq!(chat.updated, 1_704_067_200);
        assert_eq!(chat.agent.id, "claude");
        assert_eq!(chat.config.model.as_deref(), Some("some-model"));
        assert_eq!(chat.draft.text, "draft");
        let usage = chat.reported_usage.as_ref().unwrap();
        assert_eq!((usage.turns, usage.tokens), (1, 53));
        assert!(
            matches!(&chat.items[0], Item::Text {role:Role::User,text,files}
            if text == "Fix 🦀" && files[0].name() == "notes.txt" && files[0].inline_at() == Some(text.len()))
        );
        assert!(
            matches!(&chat.items[1], Item::Tool(tool) if tool.status == "completed"
            && matches!(tool.content.last(), Some(ToolContent::Text(text)) if text == "read result"))
        );
        assert!(matches!(&chat.items[2], Item::Text {role:Role::Agent,text,..} if *text == reply));
        let copy = store
            .directory()
            .join("zed")
            .join("threads")
            .join(format!("{}.json.zst", chat.id));
        assert_eq!(fs::read(copy).unwrap(), compressed);
        let chats = &state.standalone.as_ref().unwrap().chats;
        assert!(
            chats
                .iter()
                .any(|chat| chat.import_history && chat.session.as_deref() == Some("other"))
        );
        assert!(
            chats
                .iter()
                .any(|chat| chat.title == "Legacy" && chat.copyable_context().ends_with("Answer"))
        );
        state.projects[0].chats[1].title = "Local edit".into();
        state.closed_projects.push(state.projects.remove(0));
        store.save(&state).unwrap();
        let mut restored = store.load().unwrap();
        let report = import(&mut restored);
        assert_eq!((report.chats, report.external, report.existing), (0, 0, 3));
        assert_eq!(restored.closed_projects[1].chats[1].title, "Local edit");
    }

    #[test]
    fn restores_unsent_sidebar_drafts_and_resolves_opted_in_custom_sessions() {
        use base64::{Engine as _, engine::general_purpose::STANDARD};

        let temp = tempfile::tempdir().unwrap();
        let zed = temp.path().join("Zed");
        let channel = zed.join("db").join("0-stable");
        fs::create_dir_all(&channel).unwrap();
        fs::write(
            zed.join("settings.json"),
            r#"{"agent_servers":{"Example":{"command":"example-acp"}}}"#,
        )
        .unwrap();
        let db = Connection::open(channel.join("db.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE sidebar_threads(thread_id BLOB, session_id TEXT, agent_id TEXT, title TEXT);
             CREATE TABLE scoped_kv_store(namespace TEXT, key TEXT, value TEXT);
             INSERT INTO sidebar_threads VALUES (randomblob(16),'abc','Example','External');
             INSERT INTO sidebar_threads VALUES (randomblob(16),NULL,NULL,'');",
        ).unwrap();
        let id = Uuid::new_v4();
        db.execute(
            "INSERT INTO sidebar_threads VALUES (?1,NULL,'codex-acp','')",
            [id.as_bytes()],
        )
        .unwrap();
        let image = temp.path().join("test.png");
        image::RgbaImage::new(1, 1).save(&image).unwrap();
        let picture = fs::read(image).unwrap();
        let prompt = json!([
            {"type":"text","text":"Черновик "},
            {"type":"image","data":STANDARD.encode(&picture),"mimeType":"image/png"},
            {"type":"resource","resource":{"text":"embedded","uri":"file:///note.txt"}},
            {"type":"resource_link","uri":"file:///link.rs","name":"link.rs"}
        ])
        .to_string();
        db.execute(
            "INSERT INTO scoped_kv_store VALUES ('agent_draft_prompts',?1,?2)",
            params![id.to_string(), prompt],
        )
        .unwrap();
        drop(db);
        let store = Store::open(&temp.path().join("Aero")).unwrap();
        let source = Source::from_folder(zed);
        let mut state = State::default();
        let import = |state: &mut State, connections| {
            let options = Selection {
                connections,
                ..Default::default()
            };
            Import::read(&source, store.directory(), options, state)
                .unwrap()
                .apply(state)
        };
        let report = import(&mut state, false);
        assert_eq!((report.chats, report.external, report.agents), (1, 0, 0));
        assert_eq!(report.issues.len(), 1);
        let draft = &state.standalone.as_ref().unwrap().chats[0];
        assert_eq!(draft.title, "Черновик file:///link.rs");
        assert!(draft.session.is_none() && draft.items.is_empty());
        assert_eq!(draft.draft.text, "Черновик file:///link.rs");
        assert_eq!(draft.draft.files.len(), 2);
        assert_eq!(fs::read(&draft.draft.files[0]).unwrap(), picture);
        assert_eq!(fs::read(&draft.draft.files[1]).unwrap(), b"embedded");
        assert_eq!(draft.draft.inline_attachments[0].1, "Черновик ".len());
        let report = import(&mut state, true);
        assert!(report.issues.is_empty(), "{:?}", report.issues);
        assert_eq!((report.chats, report.external, report.agents), (0, 1, 1));
        let external = &state.standalone.as_ref().unwrap().chats[1];
        assert!(external.import_history && external.session.as_deref() == Some("abc"));
        assert_eq!(external.agent.id, state.agents[0].id);
        let report = import(&mut state, true);
        assert_eq!((report.chats, report.external, report.agents), (0, 0, 0));
    }

    #[test]
    fn converts_context_offsets_in_bytes_and_reports_damaged_files_individually() {
        let temp = tempfile::tempdir().unwrap();
        let zed = temp.path().join("Zed");
        let dir = zed.join("conversations");
        fs::create_dir_all(&dir).unwrap();
        let input = "Вопрос 🦀\n";
        let mut data = json!({
            "zed":"context","text":format!("{input}Reply"),"summary":"Important",
            "messages":[{"id":2,"start":0},{"id":4,"start":input.len()}],
            "message_metadata":{"2":{"role":"User"},"4":{"role":"Assistant"}}
        });
        fs::write(dir.join("one.zed.json"), data.to_string()).unwrap();
        data["messages"][1]["start"] = 1.into();
        fs::write(dir.join("bad.zed.json"), data.to_string()).unwrap();
        let store = Store::open(&temp.path().join("Aero")).unwrap();
        let mut state = State::default();
        let report = Import::read(
            &Source::from_folder(zed),
            store.directory(),
            Selection::default(),
            &state,
        )
        .unwrap()
        .apply(&mut state);
        assert_eq!(report.issues.len(), 1);
        assert!(report.issues[0].contains("bad.zed.json"));
        let chat = &state.standalone.unwrap().chats[0];
        assert!(
            matches!(&chat.items[0], Item::Text {role:Role::User,text,..} if text == "Вопрос 🦀")
        );
        assert!(matches!(&chat.items[1], Item::Text {role:Role::Agent,text,..} if text == "Reply"));
    }

    #[test]
    fn imports_bundles_and_opted_in_connections_without_overwriting_or_copying_credentials() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("Zed");
        let config = data.join("config");
        let extension = data.join("extensions").join("installed").join("theme");
        let skill = config.join("skills").join("test-skill");
        for dir in [extension.join("themes"), skill.join("scripts")] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(extension.join("extension.wasm"), [0, 1, 2]).unwrap();
        fs::write(
            extension.join("themes").join("custom.json"),
            r##"{"themes":[{"name":"Breeze","appearance":"light","style":{"text.accent":"#12ab34ff"}}]}"##,
        ).unwrap();
        fs::write(skill.join("SKILL.md"), "---\nname: test-skill\n---\n").unwrap();
        fs::write(skill.join("scripts").join("example.txt"), "file").unwrap();
        fs::write(config.join("keymap.json"), "[]").unwrap();
        fs::write(config.join("settings.json"), r#"{
            // Zed uses JSONC
            "theme": "Breeze", "ui_font_size": 19,
            "agent": {"default_model":{"provider":"openai","model":"chosen"}},
            "agent_servers": {"Custom":{"command":"example","args":["--acp"]}},
            "context_servers": {
                "remote":{"url":"https://example.org/mcp"},
                "manual":{"url":"https://example.org/private","headers":{"Authorization":"do-not-import"}},
            },
        }"#).unwrap();
        let source = Source::from_folder(data);
        let store = Store::open(&temp.path().join("Aero")).unwrap();
        let dest = store.directory();
        let mut state = State::default();
        let apply = |options, state: &mut State| {
            Import::read(&source, dest, options, state)
                .unwrap()
                .apply(state)
        };
        let report = apply(Selection::default(), &mut state);
        assert_eq!(report.extensions, 1);
        assert!(
            state.agents.is_empty()
                && !dest.join("skills").exists()
                && !dest.join("mcp.json").exists()
        );
        let copies = dest
            .join("zed")
            .join("extensions")
            .join("installed")
            .join("theme");
        assert_eq!(fs::read(copies.join("extension.wasm")).unwrap(), [0, 1, 2]);
        assert!(copies.join("themes").join("custom.json").is_file());
        fs::write(copies.join("extension.wasm"), "keep").unwrap();
        let all = Selection {
            preferences: true,
            connections: true,
            skills: true,
            ..Default::default()
        };
        let report = apply(all, &mut state);
        assert_eq!(report.issues.len(), 1, "{:?}", report.issues);
        assert!(report.issues[0].contains("manual") && !report.issues[0].contains("do-not-import"));
        assert!(state.settings.theme == Theme::Light);
        assert_eq!(state.settings.accent, [0x12, 0xab, 0x34]);
        assert_eq!(state.settings.reply_size, 19.0);
        assert_eq!(
            state.new_project_chat().config.model.as_deref(),
            Some("chosen")
        );
        assert!(
            dest.join("zed")
                .join("config")
                .join("keymap.json")
                .is_file()
        );
        assert_eq!(fs::read(copies.join("extension.wasm")).unwrap(), b"keep");
        assert!(
            dest.join("skills")
                .join("test-skill")
                .join("scripts")
                .join("example.txt")
                .is_file()
        );
        assert_eq!((report.agents, report.servers, report.skills), (1, 1, 1));
        let report = apply(all, &mut state);
        assert_eq!((report.agents, report.servers, report.skills), (0, 0, 0));
        let servers = mcp::load(&dest.join("mcp.json")).unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name(), "remote");
    }
}
