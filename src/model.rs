use crate::locale::{Language, tr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

pub(crate) mod zed;

#[derive(Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

pub const COPILOT_PACKAGE: &str = "@github/copilot";
pub const CURSOR_PROGRAM: &str = "cursor-agent";

pub fn presets() -> [Agent; 4] {
    let [codex, copilot, claude] = [
        ("codex", "Codex", "@agentclientprotocol/codex-acp", None),
        (
            "copilot",
            "GitHub Copilot",
            COPILOT_PACKAGE,
            Some("--acp"),
        ),
        (
            "claude",
            "Claude Code",
            "@agentclientprotocol/claude-agent-acp",
            None,
        ),
    ]
    .map(|(id, name, package, arg)| Agent {
        id: id.into(),
        name: name.into(),
        program: "npx".into(),
        args: ["--yes", package]
            .into_iter()
            .chain(arg)
            .map(str::to_owned)
            .collect(),
    });
    [
        codex,
        copilot,
        claude,
        Agent {
            id: "cursor".into(),
            name: "Cursor".into(),
            program: CURSOR_PROGRAM.into(),
            args: vec!["acp".into()],
        },
    ]
}

pub const DEFAULT_ACCENT: [u8; 3] = [235, 151, 115];

pub(crate) fn parse_accent(input: &str) -> Option<[u8; 3]> {
    let input = input.trim();
    let digits = input.strip_prefix('#').unwrap_or(input);
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Black,
    Graphite,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub serif: bool,
    pub reply_size: f32,
    pub paragraph_gap: f32,
    pub custom_title: bool,
    pub auto_update: bool,
    pub language: Language,
    pub accent: [u8; 3],
    pub zoom: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turbo: Option<bool>,
}

impl Settings {
    pub fn turbo(&self) -> bool {
        self.turbo.unwrap_or_default()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            serif: true,
            reply_size: 17.5,
            paragraph_gap: 12.0,
            custom_title: cfg!(windows),
            auto_update: true,
            language: Language::Ru,
            accent: DEFAULT_ACCENT,
            zoom: 1.0,
            turbo: None,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub projects: Vec<Project>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<ProjectFolder>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub closed_projects: Vec<Project>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standalone: Option<Project>,
    pub agents: Vec<Agent>,
    pub selected: Option<Uuid>,
    pub active_project: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_agent: Option<String>,
    #[serde(skip_serializing_if = "SessionConfig::is_empty")]
    pub last_agent_config: SessionConfig,
    pub settings: Settings,
}

impl State {
    pub fn chat_groups(&self) -> impl Iterator<Item = &Project> {
        self.standalone.iter().chain(&self.projects)
    }

    pub fn chat_groups_mut(&mut self) -> impl Iterator<Item = &mut Project> {
        self.standalone.iter_mut().chain(&mut self.projects)
    }

    pub fn is_standalone(&self, id: Uuid) -> bool {
        self.standalone.as_ref().is_some_and(|group| group.id == id)
    }

    pub fn group_name(&self, group: &Project) -> String {
        if self.is_standalone(group.id) {
            tr("Без проекта", "No project").into()
        } else {
            group.name()
        }
    }

    pub fn folder_for(&self, project: Uuid) -> Option<&ProjectFolder> {
        self.folders.iter().find(|folder| folder.projects.contains(&project))
    }

    pub fn group_label(&self, project: &Project) -> String {
        let name = self.group_name(project);
        match self.folder_for(project.id) {
            Some(folder) => format!("{name} · {}", folder.name),
            None => name,
        }
    }

    pub fn save_folder(&mut self, mut folder: ProjectFolder) {
        // Editing a folder can move several projects out of other folders at once.
        for other in &mut self.folders {
            if other.id != folder.id {
                other.projects.retain(|id| !folder.projects.contains(id));
            }
        }
        if let Some(current) = self.folders.iter_mut().find(|f| f.id == folder.id) {
            if !folder.projects.is_subset(&current.projects) {
                folder.collapsed = false;
            }
            *current = folder;
        } else {
            self.folders.push(folder);
        }
    }

    pub fn move_project(&mut self, project: Uuid, destination: Option<Uuid>) -> bool {
        if !self.projects.iter().any(|p| p.id == project)
            || destination.is_some_and(|id| !self.folders.iter().any(|f| f.id == id))
        {
            return false;
        }
        let mut changed = false;
        for folder in &mut self.folders {
            if Some(folder.id) == destination {
                changed |= folder.projects.insert(project);
                changed |= std::mem::take(&mut folder.collapsed);
            } else {
                changed |= folder.projects.remove(&project);
            }
        }
        changed
    }

    pub fn new_project_chat(&self) -> Chat {
        let selected = self.selected.and_then(|id| {
            self.chat_groups()
                .flat_map(|project| &project.chats)
                .find(|chat| chat.id == id)
        });
        let id = selected
            .map(|chat| chat.agent.id.as_str())
            .or(self.last_agent.as_deref());
        let agent = presets()
            .into_iter()
            .chain(self.agents.iter().cloned())
            .find(|agent| Some(agent.id.as_str()) == id)
            .unwrap_or_else(|| presets()[0].clone());
        let mut chat = Chat::new(agent);
        if Some(chat.agent.id.as_str()) == id {
            chat.config
                .clone_from(selected.map_or(&self.last_agent_config, |chat| &chat.config));
        }
        chat
    }

    pub fn archive_chat(&mut self, project_id: Uuid, chat_id: Uuid) -> bool {
        let Some(project) = self.chat_groups_mut().find(|p| p.id == project_id) else {
            return false;
        };
        let Some(index) = project
            .chats
            .iter()
            .position(|chat| chat.id == chat_id && !chat.archived)
        else {
            return false;
        };
        project.chats[index].archived = true;
        let next = project.nearby_active_chat(index);
        if project.last_chat == Some(chat_id) {
            project.last_chat = next;
        }
        if self.selected == Some(chat_id) {
            self.selected = next;
        }
        true
    }

    pub fn select_chat(&mut self, project_id: Uuid, chat_id: Uuid) -> Option<bool> {
        let project = self.chat_groups_mut().find(|p| p.id == project_id)?;
        let chat = project.chats.iter_mut().find(|chat| chat.id == chat_id)?;
        let restored = std::mem::take(&mut chat.archived);
        if restored {
            project.collapsed = false;
        }
        project.last_chat = Some(chat_id);
        let agent = chat.agent.id.clone();
        let config = chat.config.clone();
        if let Some(folder) = self.folders.iter_mut().find(|f| f.projects.contains(&project_id)) {
            folder.collapsed = false;
        }
        self.active_project = Some(project_id);
        self.selected = Some(chat_id);
        self.last_agent = Some(agent);
        self.last_agent_config = config;
        Some(restored)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderIcon {
    #[default]
    Folder,
    Briefcase,
    Code,
    Rocket,
    Flask,
    Book,
    Gamepad,
    House,
    Star,
    Heart,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ProjectFolder {
    pub id: Uuid,
    pub name: String,
    pub color: [u8; 3],
    #[serde(default)]
    pub icon: FolderIcon,
    #[serde(default)]
    pub collapsed: bool,
    // Closed projects keep their place until they are reopened or the folder is removed.
    #[serde(default)]
    pub projects: BTreeSet<Uuid>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: Uuid,
    pub path: PathBuf,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub last_chat: Option<Uuid>,
    pub chats: Vec<Chat>,
}

impl Project {
    pub fn new(path: PathBuf) -> Self {
        Self {
            id: Uuid::new_v4(),
            path,
            collapsed: false,
            last_chat: None,
            chats: Vec::new(),
        }
    }

    pub fn standalone() -> Option<Self> {
        let home = directories::BaseDirs::new()?;
        let path = dunce::canonicalize(home.home_dir()).ok()?;
        path.is_dir().then(|| Self::new(path))
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }

    pub fn preferred_active_chat(&self) -> Option<Uuid> {
        self.last_chat
            .filter(|id| {
                self.chats
                    .iter()
                    .any(|chat| chat.id == *id && !chat.archived)
            })
            .or_else(|| {
                self.chats
                    .iter()
                    .find(|chat| !chat.archived)
                    .map(|chat| chat.id)
            })
    }

    pub fn nearby_active_chat(&self, index: usize) -> Option<Uuid> {
        let (before, after) = self.chats.split_at(index);
        after
            .iter()
            .chain(before.iter().rev())
            .find(|chat| !chat.archived)
            .map(|chat| chat.id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, Value>,
}

impl SessionConfig {
    fn is_empty(&self) -> bool {
        self.model.is_none() && self.options.is_empty()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: Uuid,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub updated: i64,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub unread: bool,
    #[serde(default, rename = "turbo", skip_serializing)]
    legacy_turbo: bool,
    pub title: String,
    pub agent: Agent,
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub import_history: bool,
    #[serde(flatten)]
    pub config: SessionConfig,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub handoff: String,
    #[serde(default, skip_serializing_if = "is_zero_index")]
    compacted_through: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sent_text_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reported_usage: Option<ReportedUsage>,
    #[serde(default, skip_serializing_if = "DraftRecord::is_empty")]
    pub draft: DraftRecord,
    pub items: Arc<Vec<Item>>,
}

impl Chat {
    // Autosave snapshots share unchanged transcripts with the UI.
    pub fn items_mut(&mut self) -> &mut Vec<Item> {
        Arc::make_mut(&mut self.items)
    }

    pub fn switch_agent(&mut self, agent: Agent) {
        if !self.items.is_empty() {
            self.items_mut().push(Item::AgentChanged(agent.name.clone()));
        }
        self.agent = agent;
        self.session = None;
        self.import_history = false;
        self.config = SessionConfig::default();
    }

    pub fn has_default_title(&self) -> bool {
        !self.import_history && self.items.is_empty() && self.title == "Новый чат"
    }

    pub fn display_title(&self) -> &str {
        if self.has_default_title() {
            tr("Новый чат", "New chat")
        } else {
            &self.title
        }
    }

    pub fn new(agent: Agent) -> Self {
        Self {
            id: Uuid::new_v4(),
            pinned: false,
            updated: time::OffsetDateTime::now_utc().unix_timestamp(),
            archived: false,
            unread: false,
            legacy_turbo: false,
            title: "Новый чат".into(),
            agent,
            session: None,
            import_history: false,
            config: SessionConfig::default(),
            handoff: String::new(),
            compacted_through: 0,
            sent_text_bytes: 0,
            reported_usage: None,
            draft: DraftRecord::default(),
            items: Arc::default(),
        }
    }

    pub fn append(&mut self, role: Role, text: &str) {
        self.updated = time::OffsetDateTime::now_utc().unix_timestamp();
        let items = self.items_mut();
        if let Some(Item::Text {
            role: last_role,
            text: last,
            ..
        }) = items.last_mut()
            && *last_role == role
            && role != Role::User
            && role != Role::Notice
        {
            last.push_str(text);
        } else {
            items.push(Item::Text {
                role,
                text: text.into(),
                files: Vec::new(),
            });
        }
    }

    fn transcript(items: &[Item]) -> impl DoubleEndedIterator<Item = (Role, String)> + '_ {
        items.iter().filter_map(|item| match item {
            Item::Text { role, text, files } if matches!(role, Role::User | Role::Agent) => {
                let context = if files.is_empty() {
                    text.clone()
                } else {
                    let names: Vec<_> = files.iter().map(MessageFile::name).collect();
                    format!("{text}\nAttached files: {}", names.join(", "))
                };
                Some((*role, context))
            }
            _ => None,
        })
    }

    pub fn can_fork(&self) -> bool {
        self.items.iter().any(|item| {
            matches!(
                item,
                Item::Text {
                    role: Role::User,
                    ..
                }
            )
        })
    }

    pub fn new_with_same_config(&self) -> Self {
        let mut chat = Self::new(self.agent.clone());
        chat.config.clone_from(&self.config);
        chat
    }

    pub fn fork(&self) -> Self {
        let mut chat = self.new_with_same_config();
        chat.handoff = self.handoff_summary(&self.items, &self.items);
        chat
    }

    pub fn edit_branch(&self, index: usize) -> Option<Self> {
        let Item::Text { role: Role::User, text, files } = self.items.get(index)? else {
            return None;
        };
        let mut chat = self.new_with_same_config();
        chat.handoff = if index == 0 {
            self.handoff.clone()
        } else {
            self.handoff_summary(&self.items[..index], &self.items[..index])
        };
        chat.title = format!("{} · {}", tr("Ветка", "Branch"), self.display_title());
        chat.draft.text = text.clone();
        if !files.is_empty() {
            chat.append(Role::Notice, tr("Прикрепите нужные файлы заново.", "Reattach any files you need."));
        }
        Some(chat)
    }

    pub fn has_context(&self) -> bool {
        !self.handoff.is_empty()
            || self.items.iter().any(|item| {
                matches!(
                    item,
                    Item::Text {
                        role: Role::User | Role::Agent,
                        ..
                    }
                )
            })
    }

    pub fn copyable_context(&self) -> String {
        let mut context = self.handoff.trim_end().to_owned();
        for (role, text) in Self::transcript(&self.items) {
            if !context.is_empty() {
                context.push_str("\n\n");
            }
            context.push_str(if role == Role::User {
                tr("Пользователь: ", "User: ")
            } else {
                tr("Агент: ", "Agent: ")
            });
            context.push_str(&text);
        }
        context
    }

    pub fn recovery_context(&self, has_pending_prompt: bool) -> String {
        const LIMIT: usize = 16 * 1024;
        const SUMMARY_ROOM: usize = 4096;
        let items = if has_pending_prompt {
            self.items
                .iter()
                .rposition(is_user_message)
                .map_or(self.items.as_slice(), |index| &self.items[..index])
        } else {
            &self.items
        };
        let boundary = self.compacted_through.min(items.len());
        let mut context = if boundary == 0 {
            self.handoff.clone()
        } else {
            self.compacted_context(&items[..boundary])
        };
        let mut turns = Vec::new();
        let mut bytes = context.len();
        let mut overflow = false;
        let mut turn = Vec::new();
        let mut turn_bytes = 0;
        for (role, text) in Self::transcript(&items[boundary..]).rev() {
            let prefix = if role == Role::User {
                "User: "
            } else {
                "Agent: "
            };
            turn_bytes += prefix.len() + text.len() + 1;
            if bytes + turn_bytes > LIMIT - SUMMARY_ROOM {
                overflow = true;
                break;
            }
            turn.push(format!("{prefix}{text}\n"));
            if role == Role::User {
                bytes += turn_bytes;
                turns.push(std::mem::take(&mut turn));
                turn_bytes = 0;
            }
        }
        if overflow {
            context = self.handoff_summary(items, items);
        }
        for turn in turns.into_iter().rev() {
            for entry in turn.into_iter().rev() {
                context.push_str(&entry);
            }
        }
        context
    }

    pub fn can_compact(&self) -> bool {
        !self.archived && self.uncompacted_items().iter().any(is_user_message)
    }

    pub fn should_compact(&self, usage: Option<(u64, u64)>) -> bool {
        if !self.can_compact() {
            return false;
        }
        if let Some((used, size)) = usage.filter(|&(_, size)| size > 0) {
            return used >= size - size / 5;
        }
        const TEXT_LIMIT: usize = 64 * 1024;
        let mut bytes = 0usize;
        for item in self.uncompacted_items() {
            bytes = bytes.saturating_add(match item {
                Item::Text { role, text, files } if *role != Role::Notice => {
                    text.len()
                        + files
                            .iter()
                            .map(|file| file.name().len() + file.preview_text().map_or(0, str::len))
                            .sum::<usize>()
                }
                Item::Tool(tool) => {
                    tool.title.len()
                        + tool.content.iter().map(|content| match content {
                            ToolContent::Text(text) => text.len(),
                            ToolContent::Diff { path, old, new } => {
                                path.len() + old.as_deref().map_or(0, str::len) + new.len()
                            }
                        }).sum::<usize>()
                }
                Item::Plan(steps) => steps.iter().map(|step| step.content.len()).sum(),
                _ => 0,
            });
            if bytes >= TEXT_LIMIT {
                return true;
            }
        }
        false
    }

    pub fn compact(&mut self) {
        self.append(
            Role::Notice,
            tr(
                "Контекст сжат. История чата сохранена.",
                "Context compacted. Chat history is unchanged.",
            ),
        );
        self.compacted_through = self.items.len();
        self.session = None;
    }

    fn uncompacted_items(&self) -> &[Item] {
        &self.items[self.compacted_through.min(self.items.len())..]
    }

    fn compacted_context(&self, items: &[Item]) -> String {
        let Some(last) = items.iter().rposition(is_user_message) else {
            return self.handoff_summary(items, items);
        };
        let mut latest = String::new();
        for (role, text) in Self::transcript(&items[last..]) {
            let prefix = if role == Role::User {
                "User: "
            } else {
                "Agent: "
            };
            if latest.len() + prefix.len() + text.len() + 1 > 4096 {
                return self.handoff_summary(items, items);
            }
            latest.push_str(&format!("{prefix}{text}\n"));
        }
        self.handoff_summary(&items[..last], items) + &latest
    }

    fn handoff_summary(&self, transcript: &[Item], work: &[Item]) -> String {
        fn excerpt(text: &str, max: usize) -> &str {
            let text = text.trim();
            &text[..text.floor_char_boundary(max.min(text.len()))]
        }

        let mut summary = String::new();
        let mut field = |label: &str, text: &str, max| {
            let text = text.trim();
            if !text.is_empty() {
                summary.push_str(label);
                summary.push_str(excerpt(text, max));
                if text.len() > max {
                    summary.push('…');
                }
                summary.push('\n');
            }
        };

        let latest_request = Self::transcript(transcript)
            .rev()
            .find(|(role, _)| *role == Role::User)
            .map(|(_, text)| text);
        if self.handoff.is_empty() {
            if let Some((_, text)) = Self::transcript(transcript).find(|(role, _)| *role == Role::User)
                && latest_request.as_ref() != Some(&text)
            {
                field(tr("Первый запрос: ", "Initial request: "), &text, 480);
            }
        } else {
            field(
                tr("Прежний контекст:\n", "Earlier handoff:\n"),
                &self.handoff,
                560,
            );
        }
        if let Some(text) = latest_request {
            field(tr("Последний запрос: ", "Latest request: "), &text, 720);
        }
        if let Some((_, text)) = Self::transcript(transcript)
            .rev()
            .find(|(role, _)| *role == Role::Agent)
        {
            field(
                tr(
                    "Последний ответ (фрагмент): ",
                    "Latest agent reply (excerpt): ",
                ),
                &text,
                1200,
            );
        }
        if let Some(plan) = work.iter().rev().find_map(|item| match item {
            Item::Plan(plan) => Some(plan),
            _ => None,
        }) {
            let steps = plan
                .iter()
                .filter(|step| step.status != "completed")
                .take(5)
                .map(|step| excerpt(&step.content, 100))
                .collect::<Vec<_>>()
                .join("; ");
            field(
                tr("Незавершённые пункты плана: ", "Unfinished plan: "),
                &steps,
                520,
            );
        }
        let mut paths = Vec::new();
        for path in work.iter().rev().flat_map(|item| match item {
            Item::Tool(tool) => tool
                .content
                .iter()
                .filter_map(|content| match content {
                    ToolContent::Diff { path, .. } => Some(path.as_str()),
                    _ => None,
                })
                .collect(),
            Item::Text { files, .. } => files.iter().map(MessageFile::name).collect::<Vec<_>>(),
            _ => Vec::new(),
        }) {
            if !paths.contains(&path) {
                paths.push(path);
                if paths.len() == 5 {
                    break;
                }
            }
        }
        field(
            tr(
                "Вложения и изменённые файлы: ",
                "Attachments and changed files: ",
            ),
            &paths.join(", "),
            400,
        );
        summary
    }
}

fn is_zero_index(value: &usize) -> bool {
    *value == 0
}

fn is_user_message(item: &Item) -> bool {
    matches!(item, Item::Text { role: Role::User, .. })
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ReportedUsage {
    pub turns: u64,
    pub tokens: u64,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftRecord {
    pub text: String,
    pub files: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachment_modes: Vec<(PathBuf, crate::attachment::AttachmentMode)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "inline_images")]
    pub inline_attachments: Vec<(PathBuf, usize)>,
}

impl DraftRecord {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.files.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Agent,
    Thought,
    Notice,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Item {
    AgentChanged(String),
    Text {
        role: Role,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<MessageFile>,
    },
    // A write to a snapshotted chat must not copy past tools' output and diffs.
    Tool(Arc<Tool>),
    Plan(Vec<Step>),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageFile {
    Name(String),
    Inline {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<Arc<str>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview_text: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        directory: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inline_at: Option<usize>,
    },
}

impl MessageFile {
    pub fn image(source: &str, at: usize) -> Self {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let preview = STANDARD
            .decode(source)
            .ok()
            .and_then(|bytes| crate::attachment::make_preview(&bytes))
            .map(Arc::from);
        Self::Inline {
            name: tr("Изображение.png", "Image.png").into(),
            preview,
            preview_text: None,
            directory: false,
            inline_at: Some(at),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Name(name) | Self::Inline { name, .. } => name,
        }
    }

    pub fn preview(&self) -> Option<&str> {
        match self {
            Self::Name(_) => None,
            Self::Inline { preview, .. } => preview.as_deref(),
        }
    }

    pub fn preview_text(&self) -> Option<&str> {
        match self {
            Self::Name(_) => None,
            Self::Inline { preview_text, .. } => preview_text.as_deref(),
        }
    }

    pub fn is_directory(&self) -> bool {
        matches!(self, Self::Inline { directory: true, .. })
    }

    pub fn inline_at(&self) -> Option<usize> {
        match self {
            Self::Name(_) => None,
            Self::Inline { inline_at, .. } => *inline_at,
        }
    }
}

impl From<&crate::attachment::Attachment> for MessageFile {
    fn from(file: &crate::attachment::Attachment) -> Self {
        let name = file.name.clone();
        let preview_text = file.preview_text();
        if file.preview.is_some() || preview_text.is_some() || file.inline_at.is_some() {
            Self::Inline {
                name,
                preview: file.preview.clone(),
                preview_text,
                directory: file.is_directory(),
                inline_at: file.inline_at,
            }
        } else {
            Self::Name(name)
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Tool {
    pub id: String,
    pub title: String,
    pub status: String,
    pub content: Vec<ToolContent>,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum ToolContent {
    Text(String),
    Diff {
        path: String,
        old: Option<String>,
        new: String,
    },
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Step {
    pub content: String,
    pub status: String,
}

pub struct Store {
    path: PathBuf,
    _lock: fs::File,
}

impl Store {
    pub fn is_new(&self) -> bool {
        matches!(self.path.try_exists(), Ok(false))
    }

    pub fn directory(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }

    pub fn locate() -> io::Result<Self> {
        Self::open(&Self::data_dir()?)
    }

    pub fn mcp_path() -> io::Result<PathBuf> {
        Ok(Self::data_dir()?.join("mcp.json"))
    }

    pub fn data_dir() -> io::Result<PathBuf> {
        if let Some(dir) = std::env::var_os("AERO_DATA_DIR").filter(|dir| !dir.is_empty()) {
            return Ok(PathBuf::from(dir));
        }
        let dir = directories::ProjectDirs::from("", "", "Aero").ok_or_else(|| {
            io::Error::other(tr(
                "Каталог данных недоступен",
                "The data directory is unavailable",
            ))
        })?;
        Ok(dir.data_local_dir().to_owned())
    }

    pub(crate) fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("workspace.lock"))?;
        lock.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => io::Error::other(tr(
                "Этот каталог истории уже открыт в Aero",
                "This history directory is already open in Aero",
            )),
            fs::TryLockError::Error(error) => error,
        })?;
        Ok(Self {
            path: dir.join("workspace.json"),
            _lock: lock,
        })
    }

    pub fn load(&self) -> io::Result<State> {
        match fs::File::open(&self.path) {
            Ok(mut file) => {
                // Slice parsing is faster, but don't buffer a second copy of a huge history.
                let mut state: State = if file.metadata()?.len() <= 128 * 1024 * 1024 {
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes)?;
                    serde_json::from_slice(&bytes)?
                } else {
                    serde_json::from_reader(io::BufReader::new(file))?
                };
                if state.settings.turbo.is_none() {
                    let turbo = state
                        .chat_groups()
                        .flat_map(|project| &project.chats)
                        .any(|chat| {
                            Some(chat.id) == state.selected && !chat.archived && chat.legacy_turbo
                        });
                    state.settings.turbo = Some(turbo);
                }
                Ok(state)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(State::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, state: &State) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(self.directory())?;
        {
            let mut writer = io::BufWriter::with_capacity(128 * 1024, file.as_file_mut());
            serde_json::to_writer(&mut writer, state)?;
            writer.flush()?;
        }
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_workspaces_enable_updates_and_keep_an_explicit_opt_out() {
        let mut state: State = serde_json::from_str(r#"{"settings":{"language":"en"}}"#).unwrap();
        assert!(state.settings.auto_update);
        state.settings.auto_update = false;
        let restored: State = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert!(!restored.settings.auto_update);
        assert!(restored.settings.language == Language::En);
    }

    #[test]
    fn copyable_context_keeps_handoff_and_full_transcript_only() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.append(Role::Notice, "Connection notice");
        chat.append(Role::Thought, "Private thought");
        assert!(!chat.has_context());
        assert!(chat.copyable_context().is_empty());

        chat.handoff = "Previous context\n".into();
        assert!(chat.has_context());
        chat.items_mut().push(Item::Text {
            role: Role::User,
            text: "Review this file".into(),
            files: vec![MessageFile::Name("notes.txt".into())],
        });
        let answer = "Full answer\n".repeat(2000);
        chat.append(Role::Agent, &answer);
        assert_eq!(
            chat.copyable_context(),
            format!(
                "Previous context\n\n{}Review this file\nAttached files: notes.txt\n\n{}{answer}",
                tr("Пользователь: ", "User: "),
                tr("Агент: ", "Agent: ")
            )
        );
    }

    #[test]
    fn recovery_keeps_newest_complete_turn_with_bounded_summary() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.append(Role::User, "Original goal");
        chat.append(Role::Agent, &"🦀".repeat(9000));
        chat.append(Role::User, "Latest request");
        chat.append(Role::Agent, "Latest answer");
        let context = chat.recovery_context(false);
        assert!(context.len() <= 16 * 1024);
        assert!(context.contains("Original goal"));
        assert!(!context.contains('🦀'));
        assert!(context.ends_with("User: Latest request\nAgent: Latest answer\n"));
        assert_eq!(Chat::transcript(&chat.items).count(), 4);
        chat.append(Role::User, "Waiting for sign-in");
        chat.append(Role::Agent, "Interrupted reply");
        assert_eq!(chat.recovery_context(true), context);
    }

    #[test]
    fn compaction_survives_reload_without_changing_the_transcript() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.session = Some("old-session".into());
        chat.config.model = Some("chosen-model".into());
        chat.draft.text = "Unsent draft".into();
        chat.append(Role::User, "Original goal");
        chat.append(Role::Agent, &"🦀".repeat(16_384));
        chat.append(Role::User, "Latest request");
        chat.append(Role::Agent, "Latest reply");
        let transcript = chat.copyable_context();
        assert!(chat.should_compact(None));
        assert!(!chat.should_compact(Some((79, 100))));
        assert!(chat.should_compact(Some((80, 100))));
        chat.compact();

        let saved = serde_json::to_string(&chat).unwrap();
        let mut restored: Chat = serde_json::from_str(&saved).unwrap();
        assert!(restored.session.is_none());
        assert_eq!(restored.config, chat.config);
        assert_eq!(restored.draft.text, "Unsent draft");
        assert_eq!(restored.copyable_context(), transcript);
        assert!(!restored.should_compact(None));
        assert!(!restored.should_compact(Some((100, 100))));
        let context = restored.recovery_context(false);
        assert!(context.len() < 8 * 1024);
        assert!(context.contains("Original goal"));
        assert!(context.ends_with("User: Latest request\nAgent: Latest reply\n"));
        restored.append(Role::User, "Pending prompt");
        assert_eq!(restored.recovery_context(true), context);
        restored.append(Role::Agent, "New reply");
        restored.compact();
        assert!(restored.recovery_context(false).contains("Original goal"));
        assert!(restored.recovery_context(false).ends_with("User: Pending prompt\nAgent: New reply\n"));
    }

    #[test]
    fn automatic_compaction_counts_tool_output_without_usage_reports() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.append(Role::User, "x");
        chat.items_mut().push(Item::Tool(Arc::new(Tool {
            content: vec![ToolContent::Text("x".repeat(64 * 1024 - 2))],
            ..Default::default()
        })));
        assert!(!chat.should_compact(None));
        chat.append(Role::Agent, "x");
        assert!(chat.should_compact(Some((0, 0))));
    }

    #[test]
    fn edit_branch_excludes_later_turns_and_preserves_the_original() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.session = Some("original".into());
        chat.append(Role::User, "Earlier request");
        chat.append(Role::Agent, "Earlier answer");
        chat.append(Role::User, "Edit this");
        chat.append(Role::Agent, "Later answer");

        let branch = chat.edit_branch(2).unwrap();
        assert_eq!(branch.draft.text, "Edit this");
        assert!(branch.handoff.contains("Earlier answer"));
        assert!(!branch.handoff.contains("Edit this"));
        assert!(!branch.handoff.contains("Later answer"));
        assert!(branch.session.is_none());
        assert!(chat.edit_branch(1).is_none());
        assert_eq!(chat.items.len(), 4);
        assert_eq!(chat.session.as_deref(), Some("original"));
    }

    #[test]
    fn fork_carries_summary_but_not_session_messages_or_usage() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.session = Some("old".into());
        chat.config.model = Some("chosen-model".into());
        chat.config.options.insert("fast".into(), true.into());
        chat.sent_text_bytes = 900;
        chat.append(Role::User, "Continue this task");
        chat.append(Role::Agent, "Ready to finish");
        chat.items_mut().push(Item::Plan(vec![Step {
            content: "Run tests".into(),
            status: "pending".into(),
        }]));
        chat.items_mut().push(Item::Tool(Arc::new(Tool {
            content: vec![ToolContent::Diff {
                path: "src/main.rs".into(),
                old: None,
                new: "diff contents".into(),
            }],
            ..Default::default()
        })));
        let new = chat.fork();
        assert_ne!(new.id, chat.id);
        assert!(new.session.is_none());
        assert_eq!(new.config, chat.config);
        assert!(new.items.is_empty());
        assert_eq!(new.sent_text_bytes, 0);
        for expected in [
            "Continue this task",
            "Ready to finish",
            "Run tests",
            "src/main.rs",
        ] {
            assert!(new.recovery_context(false).contains(expected));
        }
        assert!(!new.recovery_context(false).contains("diff contents"));
    }

    #[test]
    fn switching_agent_keeps_history_and_draft_but_resets_session() {
        let [old, new, ..] = presets();
        let mut chat = Chat::new(old);
        chat.session = Some("previous-provider-session".into());
        chat.config.model = Some("old-model".into());
        chat.config.options.insert("fast".into(), true.into());
        chat.append(Role::User, "Continue this task");
        chat.append(Role::Agent, "The first part is ready");
        chat.draft.text = "Finish it".into();
        chat.switch_agent(new);
        assert_eq!(chat.agent.id, "copilot");
        assert!(chat.session.is_none());
        assert!(chat.config.is_empty());
        assert_eq!(chat.draft.text, "Finish it");
        assert_eq!(Chat::transcript(&chat.items).count(), 2);
        assert!(
            matches!(chat.items.last(), Some(Item::AgentChanged(name)) if name == "GitHub Copilot")
        );
    }

    #[test]
    fn legacy_chat_without_archive_flag_is_active() {
        let chat = Chat::new(presets()[0].clone());
        let mut legacy = serde_json::to_value(chat).unwrap();
        legacy.as_object_mut().unwrap().remove("archived");
        let chat: Chat = serde_json::from_value(legacy).unwrap();
        assert!(!chat.archived);
    }

    #[test]
    fn archive_survives_restart_and_restore_reopens_the_same_chat() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut chat = Chat::new(presets()[0].clone());
        chat.session = Some("session-1".into());
        chat.draft.text = "Unsent draft".into();
        chat.append(Role::User, "Saved message");
        let chat_id = chat.id;
        let neighbor = Chat::new(presets()[0].clone());
        let neighbor_id = neighbor.id;
        let project_id = Uuid::new_v4();
        let mut state = State {
            projects: vec![Project {
                id: project_id,
                path: dir.path().into(),
                collapsed: true,
                last_chat: Some(chat_id),
                chats: vec![chat, neighbor],
            }],
            active_project: Some(project_id),
            selected: Some(chat_id),
            ..Default::default()
        };
        assert!(state.archive_chat(project_id, chat_id));
        assert_eq!(state.selected, Some(neighbor_id));
        assert_eq!(state.projects[0].last_chat, Some(neighbor_id));
        assert!(state.archive_chat(project_id, neighbor_id));
        assert_eq!(state.selected, None);
        assert_eq!(state.active_project, Some(project_id));

        store.save(&state).unwrap();
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        let mut state = store.load().unwrap();
        assert_eq!(state.projects[0].preferred_active_chat(), None);
        assert_eq!(state.select_chat(project_id, chat_id), Some(true));
        assert_eq!(state.selected, Some(chat_id));
        let project = &state.projects[0];
        assert!(!project.collapsed);
        assert_eq!(project.last_chat, Some(chat_id));
        let chat = &project.chats[0];
        assert!(!chat.archived);
        assert_eq!(chat.session.as_deref(), Some("session-1"));
        assert_eq!(chat.draft.text, "Unsent draft");
        assert!(matches!(&chat.items[0], Item::Text { text, .. } if text == "Saved message"));
    }

    #[test]
    fn turbo_migrates_from_the_selected_chat_only_when_no_global_setting_exists() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        assert!(!store.load().unwrap().settings.turbo());
        let chat = Chat::new(presets()[0].clone());
        let mut saved = serde_json::json!({
            "projects": [{"id": Uuid::new_v4(), "path": dir.path(), "chats": [chat]}],
            "selected": chat.id,
        });
        saved["projects"][0]["chats"][0]["turbo"] = true.into();
        fs::write(&store.path, serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(store.load().unwrap().settings.turbo());

        saved["settings"] = serde_json::json!({"turbo": false});
        fs::write(&store.path, serde_json::to_vec(&saved).unwrap()).unwrap();
        assert!(!store.load().unwrap().settings.turbo());
    }

    #[test]
    fn project_and_streamed_chat_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut chat = Chat::new(presets()[0].clone());
        chat.draft = DraftRecord {
            text: "Draft".into(),
            files: vec![dir.path().join("note.txt")],
            attachment_modes: vec![(
                dir.path().join("note.txt"),
                crate::attachment::AttachmentMode::Link,
            )],
            ..Default::default()
        };
        chat.session = Some("session-1".into());
        chat.handoff = "Previous context".into();
        chat.sent_text_bytes = 128;
        chat.reported_usage = Some(ReportedUsage {
            turns: 2,
            tokens: 1000,
        });
        chat.append(Role::User, "Вопрос");
        chat.append(Role::Agent, "Первая");
        chat.append(Role::Agent, " часть");
        let id = chat.id;
        let project = Project {
            id: Uuid::new_v4(),
            path: dir.path().into(),
            collapsed: false,
            last_chat: Some(id),
            chats: vec![chat],
        };
        let state = State {
            active_project: Some(project.id),
            projects: vec![project],
            selected: Some(id),
            settings: Settings {
                language: Language::En,
                turbo: Some(true),
                ..Default::default()
            },
            ..Default::default()
        };
        store.save(&State::default()).unwrap();
        store.save(&state).unwrap();
        assert!(Store::open(dir.path()).is_err());
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.selected, Some(id));
        assert!(loaded.settings.language == Language::En);
        let restored = &loaded.projects[0].chats[0];
        assert!(loaded.settings.turbo());
        assert_eq!(restored.draft.text, "Draft");
        assert_eq!(restored.draft.files, [dir.path().join("note.txt")]);
        assert!(restored.draft.attachment_modes[0].1 == crate::attachment::AttachmentMode::Link);
        assert_eq!(restored.handoff, "Previous context");
        assert_eq!(restored.sent_text_bytes, 128);
        let usage = restored.reported_usage.as_ref().unwrap();
        assert_eq!((usage.turns, usage.tokens), (2, 1000));
        assert_eq!(restored.session.as_deref(), Some("session-1"));
        assert_eq!(
            Chat::transcript(&restored.items).nth(1).unwrap().1,
            "Первая часть"
        );
    }
}
