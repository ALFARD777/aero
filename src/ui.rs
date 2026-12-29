mod chrome;
mod conversation;
mod desktop;
mod dictation;
mod files;
mod folders;
mod git_view;
mod markdown;
mod menu;
mod settings;
mod subagents;
mod terminal;

use crate::{
    acp::SessionEvent,
    acp::{self, Action, AuthMethod, Config, Connection, Event, Launch, Permission, SlashCommand},
    attachment::{Attachment, AttachmentMode, Prompt},
    locale::{set_language, tr},
    model::{self, Agent, DraftRecord, Item, Project, Role, State, Store},
    notify::{self, Kind},
    quota::{Limit, Provider},
};
use desktop::Notice;
use eframe::egui::{self, Context, Key, Modifiers, Vec2};
use egui_commonmark::CommonMarkCache;
use std::{
    collections::{HashMap, VecDeque},
    io,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
struct Runtime {
    started: Option<Instant>,
    last_tokens: Option<u64>,
    turn_cost: Option<String>,
    session_cost: Option<String>,
    generation: Option<Uuid>,
    title_request: Option<Uuid>,
    title_error: Option<String>,
    connection: Option<Connection>,
    connection_attempted: bool,
    connecting: bool,
    installing: Option<&'static str>,
    running: bool,
    background_process: bool,
    cancelling: bool,
    configuring: bool,
    permissions: Vec<Permission>,
    options: Vec<Config>,
    commands: Vec<SlashCommand>,
    auth: Option<(Vec<AuthMethod>, String)>,
    workspace_trust: Option<PathBuf>,
    error: Option<String>,
    pending_prompt: Option<Prompt>,
    queued_prompts: VecDeque<(Uuid, Prompt)>,
    queue_edit: Option<conversation::QueueEdit>,
    failed_prompt: Option<Prompt>,
    next_agent: Option<Agent>,
    context_usage: Option<(u64, u64)>,
    subagents: subagents::Subagents,
}

impl Runtime {
    fn select_agent(&mut self, chat: &mut model::Chat, agent: Agent) -> bool {
        if self.busy() {
            self.next_agent = Some(agent);
            if !self.cancelling
                && let Some(connection) = &self.connection
            {
                self.cancelling = connection.send(Action::Cancel);
            }
            return false;
        }
        self.finish_switch(chat, agent);
        true
    }

    fn finish_switch(&mut self, chat: &mut model::Chat, agent: Agent) {
        let failed_prompt = self.failed_prompt.take();
        let queue_edit = self.queue_edit.take().map(|mut edit| {
            edit.resume = false;
            edit
        });
        *self = Self {
            failed_prompt,
            queue_edit,
            queued_prompts: std::mem::take(&mut self.queued_prompts),
            ..Default::default()
        };
        chat.switch_agent(agent);
    }

    fn busy(&self) -> bool {
        self.connecting || self.running
    }

    fn can_start_prompt(&self) -> bool {
        !self.prompt_in_flight() && !self.configuring
    }

    fn can_send_queued_now(&self) -> bool {
        !self.configuring && self.next_agent.is_none()
    }

    fn prompt_in_flight(&self) -> bool {
        self.running || self.cancelling || self.pending_prompt.is_some()
    }

    fn agent_working(&self) -> bool {
        self.prompt_in_flight() || self.subagents.working() || !self.queued_prompts.is_empty()
    }

    fn send_prompt(&mut self, prompt: Prompt, turbo: bool) -> bool {
        self.running = self.connection.as_ref().is_some_and(|connection| {
            connection.send(Action::SetTurbo(turbo)) && connection.send(Action::Prompt(prompt))
        });
        if !self.running {
            self.error = Some(tr("Канал ACP закрыт.", "The ACP connection closed.").into());
        }
        self.running
    }

    fn blocks_archive(&self) -> bool {
        self.agent_working()
            || self.configuring
            || !self.permissions.is_empty()
            || self.next_agent.is_some()
    }

    fn reset_connection(&mut self) {
        self.connection = None;
        self.connection_attempted = false;
        self.generation = None;
        self.connecting = false;
        self.installing = None;
        self.auth = None;
        self.context_usage = None;
        self.session_cost = None;
        self.options.clear();
        self.commands.clear();
        self.background_process = false;
        self.workspace_trust = None;
        self.error = None;
    }

    fn needs_input(&self) -> bool {
        self.auth.is_some() || !self.permissions.is_empty()
    }

    fn can_compact(&self) -> bool {
        !self.connecting
            && self.can_start_prompt()
            && !self.needs_input()
            && !self.subagents.working()
            && !self.background_process
            && self.next_agent.is_none()
    }

    fn has_feedback(&self) -> bool {
        self.installing.is_some()
            || self.prompt_in_flight()
            || self.needs_input()
            || self.error.is_some()
    }
}

enum Command {
    Pin(Uuid),
    EditBranch(Uuid, usize),
    Open,
    OpenProject(PathBuf),
    OpenInFolder(Uuid),
    CloseProject(Uuid),
    NewFolder(Option<Uuid>),
    EditFolder(Uuid),
    ToggleFolder(Uuid),
    SwapFolders(usize, usize),
    RemoveFolder(Uuid),
    MoveProject(Uuid, Option<Uuid>),
    NewStandalone,
    New(Uuid),
    Fork(Uuid, Uuid),
    Compact(Uuid),
    Select(Uuid, Uuid),
    Archive(Uuid, Uuid),
    Toggle(Uuid),
    Rename(Uuid, String),
    Remove(Uuid, String),
    RemoveProject(Uuid, String),
    Settings,
}

enum Dialog {
    HomeUnavailable,
    ProjectUnavailable(PathBuf),
    Folder(folders::Editor),
    RemoveFolder(Uuid),
    Rename(Uuid, String),
    Remove(Uuid, String),
    RemoveProject(Uuid, String),
}

pub struct Aero {
    desktop: desktop::Desktop,
    files: files::Files,
    terminal: terminal::Terminal,
    state: State,
    store: Option<Arc<Store>>,
    save_at: Option<Instant>,
    pending_save: Option<mpsc::Receiver<io::Result<()>>>,
    storage_error: Option<String>,
    runtime: HashMap<Uuid, Runtime>,
    quotas: HashMap<Provider, AccountQuota>,
    drafts: HashMap<Uuid, Draft>,
    focus_input: bool,
    start_message: String,
    dictation: dictation::Dictation,
    search_focus: bool,
    search: String,
    reveal_folder: Option<Uuid>,
    sidebar: bool,
    git_view: git_view::GitView,
    history_open: bool,
    archive_only: bool,
    dialog: Option<Dialog>,
    settings_view: settings::SettingsView,
    #[cfg(all(windows, target_arch = "x86_64"))]
    updater: crate::update::Updater,
    markdown: CommonMarkCache,
    transcript_layout: conversation::TranscriptLayout,
    send: mpsc::Sender<SessionEvent>,
    receive: mpsc::Receiver<SessionEvent>,
}

#[derive(Default)]
struct AccountQuota {
    pending: Option<mpsc::Receiver<Result<Vec<Limit>, String>>>,
    result: Option<Result<Vec<Limit>, String>>,
    refresh_at: Option<Instant>,
}

impl AccountQuota {
    fn refresh(&mut self, provider: Provider, ctx: &Context) {
        let (send, receive) = mpsc::channel();
        self.pending = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(acp::account_quota(provider));
            ctx.request_repaint();
        });
    }

    fn update(&mut self, provider: Provider, ctx: &Context) {
        if let Some(pending) = &self.pending {
            self.result = Some(match pending.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err(tr(
                    "Проверка квоты неожиданно завершилась.",
                    "The quota check ended unexpectedly.",
                ).into()),
            });
            self.pending = None;
            self.refresh_at = Some(Instant::now() + Duration::from_secs(300));
        }
        match self.refresh_at.and_then(|at| at.checked_duration_since(Instant::now())) {
            Some(time) => ctx.request_repaint_after(time),
            None => self.refresh(provider, ctx),
        }
    }
}

#[derive(Default)]
struct Draft {
    prompt: Prompt,
    editor: Option<conversation::InlineEditor>,
    attachment_error: Option<String>,
    unavailable: Vec<(PathBuf, AttachmentMode)>,
}

impl Draft {
    fn restore(record: &DraftRecord) -> Self {
        let mut draft = Self::default();
        draft.prompt.text.clone_from(&record.text);
        for path in &record.files {
            let mode = record
                .attachment_modes
                .iter()
                .find(|(file, _)| file == path)
                .map_or(AttachmentMode::Auto, |(_, mode)| *mode);
            match Attachment::open(path) {
                Ok(mut file) => {
                    file.mode = mode;
                    file.inline_at = Some(
                        record
                            .inline_attachments
                            .iter()
                            .find(|(path, offset)| {
                                path == file.path() && record.text.is_char_boundary(*offset)
                            })
                            .map_or(record.text.len(), |(_, offset)| *offset),
                    );
                    draft.prompt.files.push(file);
                }
                Err(_) => draft.unavailable.push((path.clone(), mode)),
            }
        }
        draft
    }

    fn record(&self) -> DraftRecord {
        DraftRecord {
            text: self.prompt.text.clone(),
            files: self
                .prompt
                .files
                .iter()
                .map(|file| file.path().to_owned())
                .chain(self.unavailable.iter().map(|(path, _)| path.clone()))
                .collect(),
            attachment_modes: self
                .prompt
                .files
                .iter()
                .map(|file| (file.path().to_owned(), file.mode))
                .chain(self.unavailable.iter().cloned())
                .filter(|(_, mode)| *mode != AttachmentMode::Auto)
                .collect(),
            inline_attachments: self
                .prompt
                .files
                .iter()
                .filter_map(|file| Some((file.path().to_owned(), file.inline_at?)))
                .collect(),
        }
    }
}

impl Aero {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (store, state, storage_error) =
            match Store::locate().and_then(|store| store.load().map(|state| (store, state))) {
                Ok((store, state)) => (Some(store), state, None),
                Err(err) => (
                    None,
                    State::default(),
                    Some(format!(
                        "{} {err}",
                        tr("История недоступна.", "History is unavailable.")
                    )),
                ),
            };
        let mut app = Self::with_state(&cc.egui_ctx, state, store, storage_error);
        if app.store.as_ref().is_some_and(|store| store.is_new()) {
            app.settings_view.offer_import();
        }
        app
    }

    fn with_state(
        ctx: &Context,
        state: State,
        store: Option<Store>,
        storage_error: Option<String>,
    ) -> Self {
        let (send, receive) = mpsc::channel();
        set_language(state.settings.language);
        chrome::fonts(ctx);
        chrome::apply_appearance(ctx, &state.settings);
        ctx.set_zoom_factor(state.settings.zoom);
        Self {
            desktop: Default::default(),
            files: Default::default(),
            terminal: Default::default(),
            state,
            store: store.map(Arc::new),
            storage_error,
            runtime: HashMap::new(),
            quotas: HashMap::new(),
            drafts: HashMap::new(),
            save_at: None,
            pending_save: None,
            focus_input: false,
            start_message: String::new(),
            dictation: Default::default(),
            search_focus: false,
            search: String::new(),
            reveal_folder: None,
            sidebar: true,
            git_view: git_view::GitView::default(),
            history_open: false,
            archive_only: false,
            dialog: None,
            settings_view: settings::SettingsView::default(),
            #[cfg(all(windows, target_arch = "x86_64"))]
            updater: Default::default(),
            markdown: CommonMarkCache::default(),
            transcript_layout: conversation::TranscriptLayout::default(),
            send,
            receive,
        }
    }

    fn chat_mut(&mut self, id: Uuid) -> Option<&mut model::Chat> {
        self.state
            .chat_groups_mut()
            .flat_map(|project| &mut project.chats)
            .find(|chat| chat.id == id)
    }

    fn chat_group_mut(&mut self, id: Uuid) -> Option<&mut Project> {
        self.state
            .chat_groups_mut()
            .find(|project| project.id == id)
    }

    fn changed(&mut self) {
        self.desktop.invalidate_commands();
        self.save_at
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(450));
    }

    fn save_result(&mut self, result: io::Result<()>) {
        self.storage_error = result.err().map(|err| {
            format!(
                "{} {err}",
                tr("Не удалось сохранить историю.", "Could not save history.")
            )
        });
    }

    fn autosave(&mut self, ctx: &Context) {
        // Only one writer at a time. Changes during a write keep their own deadline.
        if let Some(pending) = &self.pending_save {
            let result = match pending.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(error) => Err(io::Error::other(error)),
            };
            self.pending_save = None;
            self.save_result(result);
            ctx.request_repaint();
        }
        let Some(at) = self.save_at else { return };
        if let Some(delay) = at.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(delay);
            return;
        }
        self.save_at = None;
        let Some(store) = self.store.clone() else {
            return;
        };
        let snapshot = self.state.clone();
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        match std::thread::Builder::new().spawn(move || {
            let result = store.save(&snapshot);
            drop(snapshot);
            drop(store);
            let _ = send.send(result);
            repaint.request_repaint();
        }) {
            Ok(_) => self.pending_save = Some(receive),
            Err(error) => {
                self.save_result(Err(error));
                ctx.request_repaint();
            }
        }
    }

    fn persist(&mut self) {
        if let Some(pending) = self.pending_save.take() {
            self.save_result(
                pending
                    .recv()
                    .unwrap_or_else(|error| Err(io::Error::other(error))),
            );
        }
        if (self.save_at.take().is_some() || self.storage_error.is_some())
            && let Some(store) = &self.store
        {
            self.save_result(store.save(&self.state));
        }
    }

    fn notify(&mut self, ctx: &Context, id: Uuid, notice: Notice) {
        let Some((project, chat)) = self.state.chat_groups().find_map(|project| {
            let chat = project.chats.iter().find(|chat| chat.id == id)?;
            Some((project.id, chat))
        }) else {
            return;
        };
        let focused = ctx.input(|input| input.viewport().focused).unwrap_or(true);
        let kind = if notice == Notice::AllDone {
            Kind::AllDone
        } else {
            Kind::Standard
        };
        if !focused || kind == Kind::AllDone {
            notify::show(notice.title(), chat.display_title(), kind);
        }
        if focused {
            self.desktop
                .toast(notice, chat.display_title().to_owned(), Some((project, id)));
        }
    }

    fn reading_chat(&self, ctx: &Context, id: Uuid) -> bool {
        self.state.selected == Some(id)
            && !self.settings_view.open
            && ctx.input(|input| input.viewport().focused).unwrap_or(true)
    }

    fn mark_chat_read(&mut self, ctx: &Context, id: Uuid) {
        if self.reading_chat(ctx, id)
            && let Some(chat) = self.chat_mut(id)
            && std::mem::take(&mut chat.unread)
        {
            self.changed();
            ctx.request_repaint();
        }
    }

    fn events(&mut self, ctx: &Context) -> Option<Uuid> {
        let mut all_done = None;
        // Limit work per frame when an adapter delivers a large burst of updates.
        for index in 0..512 {
            let Ok((id, generation, event)) = self.receive.try_recv() else {
                break;
            };
            if index == 511 {
                ctx.request_repaint();
            }
            let Some(runtime) = self.runtime.get_mut(&id) else {
                continue;
            };
            if let Event::Title(result) = event {
                if runtime.title_request == Some(generation) {
                    runtime.title_request = None;
                    match result {
                        Ok(title) => {
                            if let Some(chat) = self.chat_mut(id) {
                                chat.title = title;
                                self.changed();
                            }
                        }
                        Err(error) => runtime.title_error = Some(error),
                    }
                }
                continue;
            }
            if runtime.generation != Some(generation) {
                continue;
            }
            let turn_done = matches!(&event, Event::Done(_));
            let mut agent_finished = false;
            let mut turn_notice = false;
            let next_agent = if matches!(
                &event,
                Event::Done(_) | Event::Disconnected(_) | Event::WorkspaceTrustRequired(_)
            ) {
                runtime.next_agent.take()
            } else {
                None
            };
            match event {
                Event::Title(_) => unreachable!(),
                #[cfg(windows)]
                Event::Installing(tool) => runtime.installing = tool,
                Event::Session(session) => {
                    runtime.connecting = false;
                    runtime.auth = None;
                    if !runtime.cancelling
                        && let Some(prompt) = runtime.pending_prompt.clone()
                    {
                        runtime.send_prompt(prompt, self.state.settings.turbo());
                    }
                    if let Some(chat) = self.chat_mut(id) {
                        chat.session = Some(session);
                        self.changed();
                    }
                }
                Event::ImportedHistory(items) => {
                    if let Some(chat) = self.chat_mut(id)
                        && std::mem::take(&mut chat.import_history)
                    {
                        chat.items_mut().splice(..0, items);
                        self.desktop.history_matches.remove(&id);
                        self.transcript_layout.invalidate(id);
                        self.changed();
                    }
                }
                Event::SentText(bytes) => {
                    if let Some(chat) = self.chat_mut(id) {
                        chat.sent_text_bytes = chat.sent_text_bytes.saturating_add(bytes);
                        self.changed();
                    }
                }
                Event::TurnTokens(tokens) => {
                    runtime.last_tokens = Some(tokens);
                    if let Some(chat) = self.chat_mut(id) {
                        let usage = chat.reported_usage.get_or_insert_with(Default::default);
                        usage.turns = usage.turns.saturating_add(1);
                        usage.tokens = usage.tokens.saturating_add(tokens);
                        self.changed();
                    }
                }
                Event::ContextUsage { used, size } => runtime.context_usage = Some((used, size)),
                Event::TurnCost(cost) => runtime.turn_cost = Some(cost),
                Event::SessionCost(cost) => runtime.session_cost = Some(cost),
                Event::Subagent { parent, update } => {
                    agent_finished = runtime.subagents.announce(parent.as_deref(), &update);
                }
                Event::ChildUpdate(id, update) => runtime.subagents.update(&id, &update),
                Event::SessionMessage(update) => runtime.subagents.messages.update(&update),
                Event::SubagentsReset => runtime.subagents = Default::default(),
                Event::Chunk(role, text) => {
                    let unread = role == Role::Agent && !self.reading_chat(ctx, id);
                    if let Some(chat) = self.chat_mut(id) {
                        chat.append(role, &text);
                        chat.unread |= unread;
                        self.changed();
                    }
                }
                Event::Tool(value) => {
                    if let Some(chat) = self.chat_mut(id)
                        && acp::update_tool(chat.items_mut(), &value)
                    {
                        self.changed();
                    }
                }
                Event::Plan(steps) => {
                    if let Some(chat) = self.chat_mut(id) {
                        let items = chat.items_mut();
                        if let Some(Item::Plan(plan)) = items
                            .iter_mut()
                            .rev()
                            .take_while(|item| {
                                !matches!(
                                    item,
                                    Item::Text {
                                        role: Role::User,
                                        ..
                                    }
                                )
                            })
                            .find(|item| matches!(item, Item::Plan(_)))
                        {
                            *plan = steps;
                        } else {
                            items.push(Item::Plan(steps));
                        }
                        self.changed();
                    }
                }
                Event::Permission(permission) => {
                    if let Some(child) = &permission.child {
                        runtime.subagents.show(child);
                    }
                    runtime.permissions.push(permission);
                    self.notify(ctx, id, Notice::NeedsInput);
                }
                Event::PermissionClosed(ticket) => runtime
                    .permissions
                    .retain(|request| request.ticket != ticket),
                Event::Config(options) => {
                    let model = options
                        .iter()
                        .find_map(Config::model_value)
                        .map(str::to_owned);
                    let previous_model = runtime.options.iter().find_map(Config::model_value);
                    if previous_model.is_some() && previous_model != model.as_deref() {
                        runtime.context_usage = None;
                        runtime.session_cost = None;
                    }
                    let saved_options = options
                        .iter()
                        .filter(|option| option.model_value().is_none())
                        .map(|option| (option.id.clone(), option.current.clone()))
                        .collect();
                    runtime.options = options;
                    if let Some(chat) = self.chat_mut(id)
                        && (model.as_ref().is_some_and(|model| chat.config.model.as_ref() != Some(model))
                            || chat.config.options != saved_options)
                    {
                        if model.is_some() {
                            chat.config.model = model;
                        }
                        chat.config.options = saved_options;
                        let agent = chat.agent.id.clone();
                        let config = chat.config.clone();
                        if self.state.selected == Some(id) {
                            self.state.last_agent = Some(agent);
                            self.state.last_agent_config = config;
                        }
                        self.changed();
                    }
                }
                Event::Commands(commands) => runtime.commands = commands,
                Event::Configured(error) => {
                    runtime.configuring = false;
                    if error.is_some() {
                        runtime.error = error;
                    }
                }
                Event::Auth(methods, message) => runtime.auth = Some((methods, message)),
                Event::AuthRetry => runtime.auth = None,
                Event::AuthReconnect => {
                    if runtime.cancelling {
                        continue;
                    }
                    runtime.connection = None;
                    runtime.generation = None;
                    runtime.connecting = false;
                    runtime.running = false;
                    runtime.background_process = false;
                    runtime.configuring = false;
                    runtime.auth = None;
                    runtime.permissions.clear();
                    runtime.options.clear();
                    runtime.commands.clear();
                    runtime.context_usage = None;
                    runtime.session_cost = None;
                    let cwd = self.state.chat_groups().find_map(|project| {
                        project.chats.iter().any(|chat| chat.id == id).then(|| project.path.clone())
                    });
                    if !cwd.is_some_and(|cwd| self.connect_chat(ctx, id, cwd)) {
                        let runtime = self.runtime.get_mut(&id).unwrap();
                        runtime.failed_prompt = runtime.pending_prompt.take();
                        if runtime.error.is_none() {
                            runtime.error = Some(tr(
                                "Папка проекта недоступна.",
                                "The project folder is unavailable.",
                            ).into());
                        }
                    }
                }
                Event::McpWarning(message) => {
                    if let Some(chat) = self.chat_mut(id) {
                        chat.append(Role::Notice, &message);
                        self.changed();
                    }
                }
                #[cfg(windows)]
                Event::BackgroundProcess(running) => runtime.background_process = running,
                Event::Done(reason) => {
                    agent_finished = runtime.running && reason == "end_turn";
                    turn_notice = reason != "cancelled";
                    runtime.running = false;
                    runtime.pending_prompt = None;
                    runtime.cancelling = false;
                    runtime.permissions.retain(|request| request.child.is_some());
                    let notice = match reason.as_str() {
                        "cancelled" => Some(tr("Остановлено", "Stopped")),
                        "refusal" => Some(tr(
                            "Агент отклонил запрос",
                            "The agent declined the request",
                        )),
                        "max_tokens" | "max_turn_requests" => {
                            Some(tr("Агент достиг лимита", "The agent reached its limit"))
                        }
                        _ => None,
                    };
                    if let Some(notice) = notice
                        && let Some(chat) = self.chat_mut(id)
                    {
                        chat.append(Role::Notice, notice);
                        self.changed();
                    }
                }
                Event::Disconnected(_) | Event::WorkspaceTrustRequired(_) => {
                    let (error, workspace_trust) = match event {
                        Event::Disconnected(error) => (error, None),
                        Event::WorkspaceTrustRequired(cwd) => (None, Some(cwd)),
                        _ => unreachable!(),
                    };
                    if let Some(edit) = &mut runtime.queue_edit {
                        edit.resume = false;
                    }
                    if let Some(prompt) = runtime.pending_prompt.take()
                        && (error.is_some() || workspace_trust.is_some() || !runtime.running)
                    {
                        runtime.failed_prompt = Some(prompt);
                    }
                    runtime.connecting = false;
                    runtime.connection = None;
                    runtime.generation = None;
                    runtime.running = false;
                    runtime.background_process = false;
                    runtime.cancelling = false;
                    runtime.configuring = false;
                    runtime.auth = None;
                    runtime.permissions.clear();
                    runtime.options.clear();
                    runtime.commands.clear();
                    runtime.context_usage = None;
                    runtime.session_cost = None;
                    runtime.subagents.disconnect();
                    runtime.workspace_trust = workspace_trust;
                    runtime.error = error;
                }
            }
            if let Some(agent) = next_agent
                && let Some(mut runtime) = self.runtime.remove(&id)
                && let Some(chat) = self.chat_mut(id)
            {
                let agent_id = agent.id.clone();
                runtime.finish_switch(chat, agent);
                self.runtime.insert(id, runtime);
                if self.state.selected == Some(id) {
                    self.state.last_agent = Some(agent_id);
                    self.state.last_agent_config = Default::default();
                    self.focus_input = true;
                }
                self.changed();
            } else if turn_done {
                self.advance_queue(ctx, id);
            }
            if agent_finished && !self.runtime.values().any(Runtime::agent_working) {
                all_done = Some(id);
            } else if turn_notice {
                self.notify(ctx, id, Notice::Finished);
            }
        }
        all_done.filter(|_| !self.runtime.values().any(Runtime::agent_working))
    }

    fn open_project(&mut self, destination: Option<Uuid>) {
        self.dictation.cancel();
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.open_project_path(path, destination);
        }
    }

    fn open_project_path(&mut self, path: PathBuf, destination: Option<Uuid>) {
        let Ok(folder) = dunce::canonicalize(&path) else {
            self.dialog = Some(Dialog::ProjectUnavailable(path));
            return;
        };
        if !folder.is_dir() {
            self.dialog = Some(Dialog::ProjectUnavailable(path));
            return;
        }
        let index = if let Some(index) = self
            .state
            .projects
            .iter()
            .position(|project| project.path == path || project.path == folder)
        {
            index
        } else {
            let project = self
                .state
                .closed_projects
                .iter()
                .position(|project| project.path == path || project.path == folder)
                .map(|index| self.state.closed_projects.remove(index))
                .unwrap_or_else(|| Project::new(folder));
            let index = self.state.projects.len();
            self.state.projects.push(project);
            index
        };
        if let Some(id) = destination {
            self.state.move_project(self.state.projects[index].id, Some(id));
            self.reveal_folder = Some(id);
        }
        let project = &mut self.state.projects[index];
        project.collapsed = false;
        let id = project.id;
        self.history_open = false;
        if (self.state.selected.is_some() || self.start_message.is_empty())
            && let Some(chat) = project.preferred_active_chat()
        {
            self.apply(Command::Select(id, chat));
        } else {
            self.apply(Command::New(id));
        }
    }

    fn new_chat_command(&self) -> Command {
        self.state
            .active_project
            .map_or(Command::NewStandalone, Command::New)
    }

    fn chat_template(&self, project: Option<&Project>) -> model::Chat {
        let source = project.and_then(|project| {
            project.preferred_active_chat()
                .and_then(|id| project.chats.iter().find(|chat| chat.id == id))
                .or_else(|| project.chats.first())
        });
        source.map_or_else(|| self.state.new_project_chat(), model::Chat::new_with_same_config)
    }

    fn open_standalone_chat(&mut self) {
        if self.state.standalone.is_none() {
            let Some(group) = Project::standalone() else {
                self.dialog = Some(Dialog::HomeUnavailable);
                return;
            };
            self.state.standalone = Some(group);
        }
        if let Some(group) = &self.state.standalone {
            self.apply(Command::New(group.id));
        }
    }

    fn is_untouched_chat(
        chat: &model::Chat,
        draft: Option<&Draft>,
        runtime: Option<&Runtime>,
    ) -> bool {
        !chat.archived
            && !chat.pinned
            && chat.has_default_title()
            && chat.handoff.is_empty()
            && chat.draft.is_empty()
            && !draft.is_some_and(|draft| {
                !draft.prompt.text.is_empty()
                    || !draft.prompt.files.is_empty()
                    || !draft.unavailable.is_empty()
            })
            && !runtime
                .is_some_and(|runtime| runtime.agent_working() || runtime.failed_prompt.is_some())
    }

    fn apply(&mut self, command: Command) {
        match command {
            Command::Pin(id) => {
                if let Some(chat) = self.chat_mut(id) {
                    chat.pinned = !chat.pinned;
                    self.changed();
                }
            }
            Command::EditBranch(id, index) => {
                let group = self.state.chat_groups_mut()
                    .find(|group| group.chats.iter().any(|chat| chat.id == id));
                if let Some(group) = group
                    && let Some(branch) = group.chats.iter().find(|chat| chat.id == id)
                        .and_then(|chat| chat.edit_branch(index))
                {
                    let selection = (group.id, branch.id);
                    group.chats.insert(0, branch);
                    group.collapsed = false;
                    self.apply(Command::Select(selection.0, selection.1));
                }
            }
            Command::Open => self.open_project(None),
            Command::OpenProject(path) => self.open_project_path(path, None),
            Command::OpenInFolder(id) => self.open_project(Some(id)),
            Command::CloseProject(id) => {
                if let Some(project) = self.take_open_project(id) {
                    self.state.closed_projects.insert(0, project);
                    self.changed();
                }
            }
            Command::NewFolder(project) => {
                self.dialog = Some(Dialog::Folder(folders::Editor::new(
                    self.state.settings.accent,
                    project,
                )));
            }
            Command::EditFolder(id) => {
                if let Some(folder) = self.state.folders.iter().find(|f| f.id == id) {
                    self.dialog = Some(Dialog::Folder(folders::Editor::edit(folder.clone())));
                }
            }
            Command::ToggleFolder(id) => {
                if let Some(folder) = self.state.folders.iter_mut().find(|f| f.id == id) {
                    folder.collapsed = !folder.collapsed;
                    self.changed();
                }
            }
            Command::SwapFolders(from, to) => {
                self.state.folders.swap(from, to);
                self.reveal_folder = Some(self.state.folders[to].id);
                self.changed();
            }
            Command::RemoveFolder(id) => self.dialog = Some(Dialog::RemoveFolder(id)),
            Command::MoveProject(id, folder) => {
                if self.state.move_project(id, folder) {
                    self.reveal_folder = folder;
                    self.changed();
                }
            }
            Command::NewStandalone => self.open_standalone_chat(),
            Command::New(project_id) => {
                let group = self.state.chat_groups().find(|p| p.id == project_id);
                if let Some(project) = group {
                    let mut chat = self.chat_template(Some(project));
                    if self.state.selected.is_none() && !self.start_message.is_empty() {
                        chat.draft.text = std::mem::take(&mut self.start_message);
                        self.drafts.insert(chat.id, Draft::restore(&chat.draft));
                    }
                    let project = self
                        .state
                        .chat_groups_mut()
                        .find(|p| p.id == project_id)
                        .unwrap();
                    let id = chat.id;
                    project.chats.retain(|chat| {
                        let untouched = Self::is_untouched_chat(
                            chat,
                            self.drafts.get(&chat.id),
                            self.runtime.get(&chat.id),
                        );
                        if untouched {
                            self.runtime.remove(&chat.id);
                            self.drafts.remove(&chat.id);
                        }
                        !untouched
                    });
                    project.collapsed = false;
                    project.chats.insert(0, chat);
                    self.history_open = false;
                    self.clear_sidebar_search();
                    self.apply(Command::Select(project_id, id));
                }
            }
            Command::Fork(project_id, source_id) => {
                if let Some(project) = self.chat_group_mut(project_id)
                    && let Some(source) = project.chats.iter().find(|chat| chat.id == source_id)
                    && source.can_fork()
                {
                    let chat = source.fork();
                    let id = chat.id;
                    project.collapsed = false;
                    project.chats.insert(0, chat);
                    self.apply(Command::Select(project_id, id));
                }
            }
            Command::Compact(id) => {
                self.compact_chat(id, false);
                self.focus_input = true;
            }
            Command::Select(project, chat) => {
                let previous = self.state.selected;
                if let Some(restored) = self.state.select_chat(project, chat) {
                    if restored {
                        self.history_open = false;
                    }
                    self.focus_input = true;
                    if let Some(id) = previous.filter(|&id| id != chat)
                        && self
                            .state
                            .chat_groups()
                            .flat_map(|group| &group.chats)
                            .find(|chat| chat.id == id)
                            .is_some_and(|chat| {
                                Self::is_untouched_chat(
                                    chat,
                                    self.drafts.get(&id),
                                    self.runtime.get(&id),
                                )
                            })
                    {
                        self.remove_chat(id);
                    } else {
                        self.changed();
                    }
                }
            }
            Command::Archive(project, chat) => {
                if !self.runtime.get(&chat).is_some_and(Runtime::blocks_archive)
                    && self.state.archive_chat(project, chat)
                {
                    if let Some(runtime) = self.runtime.get_mut(&chat)
                        && runtime.connecting
                    {
                        runtime.reset_connection();
                    }
                    if let Some(title) = self.chat_mut(chat).map(|chat| chat.display_title().to_owned()) {
                        self.desktop.toast(Notice::Archived, title, Some((project, chat)));
                    }
                    self.changed();
                }
            }
            Command::Toggle(id) => {
                if let Some(project) = self.chat_group_mut(id) {
                    project.collapsed = !project.collapsed;
                }
                self.changed();
            }
            Command::Rename(id, title) => self.dialog = Some(Dialog::Rename(id, title)),
            Command::Remove(id, title) => self.dialog = Some(Dialog::Remove(id, title)),
            Command::RemoveProject(id, name) => self.dialog = Some(Dialog::RemoveProject(id, name)),
            Command::Settings => self.settings_view.open(),
        }
    }

    fn remove_chat(&mut self, id: Uuid) {
        let mut selected_next = None;
        for project in self.state.chat_groups_mut() {
            if let Some(index) = project.chats.iter().position(|chat| chat.id == id) {
                project.chats.remove(index);
                let next = project.nearby_active_chat(index);
                if project.last_chat == Some(id) {
                    project.last_chat = next;
                }
                selected_next = next;
                break;
            }
        }
        if self.state.selected == Some(id) {
            self.state.selected = selected_next;
        }
        self.runtime.remove(&id);
        self.drafts.remove(&id);
        self.desktop.history_matches.remove(&id);
        self.changed();
    }

    fn take_open_project(&mut self, id: Uuid) -> Option<Project> {
        let index = self
            .state
            .projects
            .iter()
            .position(|project| project.id == id)?;
        let project = self.state.projects.remove(index);
        for chat in &project.chats {
            self.runtime.remove(&chat.id);
            self.drafts.remove(&chat.id);
            self.desktop.history_matches.remove(&chat.id);
        }
        if self.state.active_project == Some(id) {
            let next = self
                .state
                .projects
                .get(index)
                .or_else(|| self.state.projects.last())
                .or(self.state.standalone.as_ref());
            self.state.active_project = next.map(|project| project.id);
            self.state.selected = next.and_then(Project::preferred_active_chat);
            self.focus_input = self.state.selected.is_some();
        }
        Some(project)
    }

    fn auto_connect_selected(&mut self, ctx: &Context) {
        let Some(id) = self.state.selected else {
            return;
        };
        if self
            .runtime
            .get(&id)
            .is_some_and(|runtime| runtime.connection_attempted)
        {
            return;
        }
        let Some(project) = self.state.chat_groups().find(|project| {
            project
                .chats
                .iter()
                .any(|chat| chat.id == id && !chat.archived)
        }) else {
            return;
        };
        self.connect_chat(ctx, id, project.path.clone());
        ctx.request_repaint();
    }

    fn set_turbo(&mut self, id: Uuid, enabled: bool) {
        self.state.settings.turbo = Some(enabled);
        for (&chat_id, runtime) in &self.runtime {
            if (!enabled || chat_id == id)
                && let Some(connection) = &runtime.connection
            {
                connection.send(Action::SetTurbo(enabled));
            }
        }
        self.changed();
    }

    fn compact_chat(&mut self, id: Uuid, automatic: bool) {
        let runtime = self.runtime.entry(id).or_default();
        if !runtime.can_compact() {
            return;
        }
        let usage = runtime.context_usage;
        let Some(chat) = self.chat_mut(id) else {
            return;
        };
        let eligible = if automatic {
            chat.should_compact(usage)
        } else {
            chat.can_compact()
        };
        if !eligible {
            return;
        }
        chat.compact();
        self.runtime.get_mut(&id).unwrap().reset_connection();
        self.changed();
    }

    fn connect_chat(&mut self, ctx: &Context, id: Uuid, cwd: PathBuf) -> bool {
        let runtime = self.runtime.entry(id).or_default();
        if runtime.connection.is_some() {
            return true;
        }
        runtime.connection_attempted = true;
        let Some(chat) = self
            .state
            .chat_groups()
            .flat_map(|project| &project.chats)
            .find(|chat| chat.id == id)
        else {
            return false;
        };
        let data_dir = match Store::data_dir() {
            Ok(path) => path,
            Err(error) => {
                runtime.error = Some(error.to_string());
                return false;
            }
        };
        let generation = Uuid::new_v4();
        runtime.subagents = Default::default();
        runtime.connection = Some(acp::connect(
            Launch {
                id,
                generation,
                cwd,
                data_dir,
                agent: chat.agent.clone(),
                saved: chat.session.clone(),
                import_history: chat.import_history,
                config: chat.config.clone(),
                context: chat.recovery_context(runtime.pending_prompt.is_some()),
                turbo: self.state.settings.turbo(),
            },
            self.send.clone(),
            ctx.clone(),
        ));
        runtime.generation = Some(generation);
        runtime.connecting = true;
        runtime.workspace_trust = None;
        runtime.error = None;
        true
    }

    fn submit(&mut self, ctx: &Context, id: Uuid, cwd: PathBuf) {
        if self
            .runtime
            .get(&id)
            .is_some_and(|runtime| runtime.configuring)
        {
            return;
        }
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
        let mut prompt = draft.prompt.clone();
        prompt.trim();
        if prompt.is_empty() || !draft.unavailable.is_empty() {
            return;
        }
        if let Err(error) = prompt.validate_attachments() {
            if let Some(draft) = self.drafts.get_mut(&id) {
                draft.attachment_error = Some(error);
            }
            ctx.request_repaint();
            return;
        }
        let runtime = self.runtime.entry(id).or_default();
        if !runtime.can_start_prompt() || !runtime.queued_prompts.is_empty() {
            runtime.queued_prompts.push_back((Uuid::new_v4(), prompt));
        } else {
            if !self.start_prompt(ctx, id, cwd, prompt) {
                return;
            }
            self.runtime.get_mut(&id).unwrap().failed_prompt = None;
        }
        self.drafts.remove(&id);
        if let Some(chat) = self.chat_mut(id) {
            chat.draft = DraftRecord::default();
        }
        self.focus_input = true;
        self.changed();
    }

    fn send_queued_now(&mut self, ctx: &Context, id: Uuid, queued: Uuid) {
        let runtime = self.runtime.get_mut(&id).unwrap();
        if !runtime.can_send_queued_now()
            || runtime.queue_edit.as_ref().is_some_and(|edit| edit.id() == queued)
        {
            return;
        }
        let Some(index) = runtime.queued_prompts.iter().position(|(id, _)| *id == queued) else {
            return;
        };
        if runtime.running && !runtime.cancelling {
            if !runtime
                .connection
                .as_ref()
                .is_some_and(|connection| connection.send(Action::Interrupt))
            {
                runtime.error = Some(tr("Канал ACP закрыт.", "The ACP connection closed.").into());
                ctx.request_repaint();
                return;
            }
            runtime.cancelling = true;
        }
        let entry = runtime.queued_prompts.remove(index).unwrap();
        runtime.queued_prompts.push_front(entry);
        self.advance_queue(ctx, id);
    }

    fn advance_queue(&mut self, ctx: &Context, id: Uuid) {
        let runtime = self.runtime.get_mut(&id).unwrap();
        if !runtime.can_start_prompt() {
            return;
        }
        let Some((queued, prompt)) = runtime.queued_prompts.front() else {
            return;
        };
        if let Some(edit) = &mut runtime.queue_edit
            && edit.id() == *queued
        {
            edit.resume = true;
            return;
        }
        let Some(project) = self.state.chat_groups().find(|project| {
            project
                .chats
                .iter()
                .any(|chat| chat.id == id && !chat.archived)
        }) else {
            return;
        };
        let prompt = prompt.clone();
        if self.start_prompt(ctx, id, project.path.clone(), prompt) {
            self.runtime
                .get_mut(&id)
                .unwrap()
                .queued_prompts
                .pop_front();
        }
    }

    fn start_prompt(&mut self, ctx: &Context, id: Uuid, cwd: PathBuf, prompt: Prompt) -> bool {
        self.compact_chat(id, true);
        if !self.connect_chat(ctx, id, cwd) {
            return false;
        }
        let runtime = self.runtime.get_mut(&id).unwrap();
        if !runtime.connecting && !runtime.send_prompt(prompt.clone(), self.state.settings.turbo())
        {
            return false;
        }
        runtime.error = None;
        runtime.pending_prompt = Some(prompt.clone());
        runtime.started = Some(Instant::now());
        runtime.last_tokens = None;
        runtime.turn_cost = None;
        let mut title_job = None;
        if let Some(chat) = self.chat_mut(id) {
            chat.updated = time::OffsetDateTime::now_utc().unix_timestamp();
            let files: Vec<_> = prompt.files.iter().map(model::MessageFile::from).collect();
            if chat.has_default_title() {
                let line = if prompt.text.is_empty() {
                    files[0].name().to_owned()
                } else {
                    prompt.text.split_whitespace().collect::<Vec<_>>().join(" ")
                };
                let subject = if prompt.text.is_empty() {
                    line.chars().take(1000).collect()
                } else {
                    prompt.text.chars().take(1000).collect()
                };
                title_job = Some((chat.agent.clone(), subject));
                chat.title = acp::short_title(&line);
            }
            chat.items_mut().push(Item::Text {
                role: Role::User,
                text: prompt.text,
                files,
            });
        }
        if let Some((agent, subject)) = title_job {
            let request = Uuid::new_v4();
            self.runtime.entry(id).or_default().title_request = Some(request);
            acp::generate_title(id, request, agent, subject, self.send.clone(), ctx.clone());
        }
        self.changed();
        true
    }

    fn shortcuts(&mut self, ctx: &Context) {
        if self.desktop.palette || self.desktop.find || self.git_view.confirming() {
            return;
        }
        if self.settings_view.open {
            self.settings_shortcuts(ctx);
            return;
        }
        if egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(Key::Escape)) {
            return;
        }
        if self.dialog.is_some() {
            if ctx.input(|input| input.key_pressed(Key::Escape)) {
                self.dialog = None;
            }
            return;
        }
        if self.dictation.active()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.dictation.cancel();
            self.focus_input = true;
            return;
        }
        if self.sidebar && !self.search.is_empty()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.clear_sidebar_search();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::Comma)) {
            egui::Popup::close_all(ctx);
            self.apply(Command::Settings);
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::O)) {
            egui::Popup::close_all(ctx);
            self.apply(Command::Open);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.desktop.open(false);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F))
            && self.state.selected.is_some()
        {
            self.desktop.open(true);
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Backtick)) {
            self.terminal.open = !self.terminal.open;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::E)) {
            self.files.open = !self.files.open;
            self.git_view.open = false;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::N)) {
            self.apply(Command::NewStandalone);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::N)) {
            self.apply(self.new_chat_command());
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_sidebar_search();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::B)) {
            self.sidebar = !self.sidebar;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G)) {
            self.toggle_git(ctx);
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::G)) {
            if self.sidebar {
                self.history_open = !self.history_open;
            } else {
                self.sidebar = true;
                self.history_open = true;
            }
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        match &mut dialog {
            Dialog::HomeUnavailable => {
                egui::Window::new(tr("Не удалось создать чат", "Could not create chat"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut keep)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(tr(
                            "Домашняя папка недоступна. Можно открыть папку проекта через Ctrl+O.",
                            "Your home folder is unavailable. You can open a project folder with Ctrl+O.",
                        ));
                    });
            }
            Dialog::ProjectUnavailable(path) => {
                egui::Window::new(tr("Не удалось открыть проект", "Could not open project"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut keep)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.set_max_width(360.0);
                        ui.label(tr(
                            "Папка проекта недоступна:",
                            "The project folder is unavailable:",
                        ));
                        ui.label(path.display().to_string());
                    });
            }
            Dialog::Folder(editor) => {
                let response = editor.show(ctx, &self.state);
                keep = !response.should_close();
                if response.inner {
                    self.reveal_folder = Some(editor.folder.id);
                    self.state.save_folder(editor.folder.clone());
                    self.sidebar = true;
                    self.history_open = false;
                    self.clear_sidebar_search();
                    self.changed();
                    keep = false;
                }
            }
            Dialog::RemoveFolder(id) => {
                let Some(folder) = self.state.folders.iter().find(|f| f.id == *id) else {
                    return;
                };
                let response = folders::confirm_removal(ctx, folder);
                keep = !response.should_close();
                if response.inner {
                    self.state.folders.retain(|f| f.id != *id);
                    self.changed();
                    keep = false;
                }
            }
            Dialog::Rename(id, title) => {
                let mut saved = false;
                egui::Window::new(tr("Переименовать чат", "Rename chat"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut keep)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        let response = ui.add(chrome::text_field(title).desired_width(300.0));
                        let enter = response.lost_focus()
                            && ui.input(|input| input.key_pressed(Key::Enter));
                        ui.horizontal(|ui| {
                            saved = ui
                                .add_enabled(
                                    !title.trim().is_empty(),
                                    egui::Button::new(tr("Сохранить", "Save")),
                                )
                                .clicked()
                                || (enter && !title.trim().is_empty());
                        });
                    });
                if saved && let Some(chat) = self.chat_mut(*id) {
                    chat.title = title.trim().into();
                    if let Some(runtime) = self.runtime.get_mut(id) {
                        runtime.title_request = None;
                        runtime.title_error = None;
                    }
                    self.changed();
                    keep = false;
                }
            }
            Dialog::Remove(id, title) => {
                let mut remove = false;
                egui::Window::new(tr("Удалить чат?", "Delete chat?"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut keep)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(title.as_str());
                        ui.add_space(10.0);
                        remove = ui.button(tr("Удалить", "Delete")).clicked();
                    });
                if remove {
                    self.remove_chat(*id);
                    keep = false;
                }
            }
            Dialog::RemoveProject(id, name) => {
                let mut remove = false;
                egui::Window::new(tr(
                    "Убрать проект и его чаты?",
                    "Remove project and its chats?",
                ))
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(name.as_str());
                    remove = ui.button(tr("Убрать проект", "Remove project")).clicked();
                });
                if remove {
                    self.state.move_project(*id, None);
                    if self.take_open_project(*id).is_some() {
                        self.changed();
                    }
                    keep = false;
                }
            }
        }
        self.dialog = keep.then_some(dialog);
    }
}

impl eframe::App for Aero {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        chrome::side_color().to_normalized_gamma_f32()
    }

    #[cfg(windows)]
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut egui::RawInput) {
        // Windows can restyle the native title bar when its theme changes.
        if ctx.cumulative_pass_nr() == 0 || ctx.system_theme() != input.system_theme {
            chrome::window_theme(ctx, self.state.settings.theme);
        }
    }

    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if let Some(id) = self.events(ctx) {
            self.notify(ctx, id, Notice::AllDone);
        }
        self.shortcuts(ctx);
        self.title_bar(ctx);
        if self.settings_view.open {
            self.settings_page(ctx);
        } else {
            self.layout(ctx);
            self.dialogs(ctx);
            self.auto_connect_selected(ctx);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(version) = self.updater.poll(
            ctx,
            self.state.settings.auto_update && self.store.is_some() && !cfg!(debug_assertions),
        ) {
            self.desktop.toast(
                Notice::Updated,
                format!(
                    "Aero {version} · {}",
                    tr("вступит в силу при следующем запуске", "takes effect next time you open Aero"),
                ),
                None,
            );
        }
        self.overlays(ctx);
        self.poll_dictation(ctx);
        chrome::update_hover_cursor(ctx);

        self.autosave(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.dictation.cancel();
        self.runtime.clear();
        self.finish_import(None);
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_during_autosave_keeps_the_latest_streamed_reply() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut app = Aero::with_state(&ctx, State::default(), Some(store), None);
        app.apply(Command::OpenProject(dir.path().into()));
        let id = app.state.selected.unwrap();
        app.chat_mut(id).unwrap().append(Role::Agent, "First");
        app.save_at = Some(Instant::now());
        app.autosave(&ctx);
        assert!(app.pending_save.is_some());

        app.chat_mut(id).unwrap().append(Role::Agent, " and last");
        app.changed();
        eframe::App::on_exit(&mut app, None);
        assert!(app.storage_error.is_none());
        drop(app);

        let restored = Store::open(dir.path()).unwrap().load().unwrap();
        assert!(matches!(
            &restored.projects[0].chats[0].items[..],
            [Item::Text { text, .. }] if text == "First and last"
        ));
    }

    #[test]
    fn opening_a_folder_moves_the_start_message_into_a_new_draft() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let dir = tempfile::tempdir().unwrap();
        app.apply(Command::OpenProject(dir.path().into()));
        let original = app.state.selected.unwrap();
        app.chat_mut(original).unwrap().append(model::Role::User, "Previous question");
        app.apply(Command::CloseProject(app.state.active_project.unwrap()));
        app.start_message = "Keep these notes".into();
        app.apply(Command::OpenProject(dir.path().into()));
        let new = app.state.selected.unwrap();
        assert_ne!(new, original);
        assert!(app.start_message.is_empty());
        assert_eq!(app.drafts[&new].prompt.text, "Keep these notes");
        assert_eq!(app.chat_mut(new).unwrap().draft.text, "Keep these notes");
        assert!(app.chat_mut(new).unwrap().items.is_empty());
        assert!(app.chat_mut(original).unwrap().draft.is_empty());
    }

    #[test]
    fn standalone_chat_shortcuts_keep_home_and_project_chats_separate() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let shortcut = |app: &mut Aero, modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    modifiers,
                    events: vec![egui::Event::Key {
                        key: Key::N,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
        };

        shortcut(&mut app, Modifiers::COMMAND);
        let first = app.state.selected.unwrap();
        let standalone = app.state.standalone.as_ref().unwrap();
        let group_id = standalone.id;
        let home = dunce::canonicalize(directories::BaseDirs::new().unwrap().home_dir()).unwrap();
        assert_eq!(standalone.path, home);
        assert!(app.state.projects.is_empty());
        app.chat_mut(first).unwrap().title = "Standalone history".into();

        let project_id = Uuid::new_v4();
        app.state.projects.push(Project {
            id: project_id,
            path: home,
            collapsed: false,
            last_chat: None,
            chats: Vec::new(),
        });
        app.apply(Command::New(project_id));
        let project_chat = app.state.selected.unwrap();
        shortcut(&mut app, Modifiers::COMMAND | Modifiers::SHIFT);
        let second = app.state.selected.unwrap();
        assert_ne!(second, first);
        assert_eq!(app.state.active_project, Some(group_id));
        assert!(app.chat_mut(project_chat).is_none());
        assert_eq!(app.state.projects[0].last_chat, None);

        app.chat_mut(second).unwrap().title = "Keep this standalone chat".into();
        app.apply(Command::Archive(group_id, first));
        let saved = serde_json::to_vec(&app.state).unwrap();
        let state: State = serde_json::from_slice(&saved).unwrap();
        let mut restored = Aero::with_state(&ctx, state, None, None);
        assert_eq!(restored.state.selected, Some(second));
        assert!(restored.chat_mut(first).unwrap().archived);
        restored.apply(Command::Select(group_id, first));
        assert!(!restored.chat_mut(first).unwrap().archived);
        restored.remove_chat(first);
        assert_eq!(restored.state.selected, Some(second));
    }

    #[test]
    fn completion_waits_for_the_last_subagent_across_chats() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let generation = Uuid::new_v4();
        for id in [first, second] {
            app.runtime.insert(
                id,
                Runtime {
                    running: true,
                    generation: Some(generation),
                    ..Runtime::default()
                },
            );
        }
        let send = app.send.clone();
        let child = |state: serde_json::Value| Event::Subagent {
            parent: None,
            update: serde_json::json!({"sessionId":"child","state":state}),
        };
        send.send((
            second,
            generation,
            child(serde_json::json!({"state": "requires_action"})),
        ))
        .unwrap();
        for id in [first, second] {
            send.send((id, generation, Event::Done("end_turn".into())))
                .unwrap();
        }
        assert_eq!(app.events(&ctx), None);

        let success = serde_json::json!({"state": "idle", "stopReason": "end_turn"});
        send.send((second, generation, child(success.clone())))
            .unwrap();
        assert_eq!(app.events(&ctx), Some(second));
        send.send((second, generation, child(success))).unwrap();
        assert_eq!(app.events(&ctx), None);
    }

    #[test]
    fn cancellation_and_disconnect_do_not_chime() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let id = Uuid::new_v4();
        let generation = Uuid::new_v4();
        for event in [Event::Done("cancelled".into()), Event::Disconnected(None)] {
            app.runtime.insert(
                id,
                Runtime {
                    running: true,
                    generation: Some(generation),
                    ..Runtime::default()
                },
            );
            app.send.send((id, generation, event)).unwrap();
            assert_eq!(app.events(&ctx), None);
        }
    }

    #[test]
    fn workspace_trust_preserves_the_unsent_prompt_for_recovery() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let id = Uuid::new_v4();
        let generation = Uuid::new_v4();
        let folder = tempfile::tempdir().unwrap();
        app.runtime.insert(
            id,
            Runtime {
                generation: Some(generation),
                connection_attempted: true,
                connecting: true,
                pending_prompt: Some(Prompt {
                    text: "Review this project".into(),
                    ..Default::default()
                }),
                ..Runtime::default()
            },
        );
        app.send
            .send((id, generation, Event::WorkspaceTrustRequired(folder.path().into())))
            .unwrap();
        app.events(&ctx);
        let runtime = &app.runtime[&id];
        assert_eq!(runtime.workspace_trust.as_deref(), Some(folder.path()));
        assert!(!runtime.connecting);
        assert_eq!(
            runtime.failed_prompt.as_ref().map(|prompt| prompt.text.as_str()),
            Some("Review this project")
        );
    }

    fn wait_for(app: &mut Aero, ctx: &Context, condition: impl Fn(&Aero) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition(app) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for an ACP event"
            );
            app.events(ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn unread_tracks_background_replies_until_the_chat_is_viewed() {
        let ctx = Context::default();
        let first = model::Chat::new(model::presets()[0].clone());
        let second = model::Chat::new(first.agent.clone());
        let (first_id, second_id) = (first.id, second.id);
        let project_id = Uuid::new_v4();
        let state = State {
            projects: vec![Project {
                id: project_id,
                path: PathBuf::new(),
                collapsed: false,
                last_chat: Some(first_id),
                chats: vec![first, second],
            }],
            selected: Some(first_id),
            active_project: Some(project_id),
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        let generation = Uuid::new_v4();
        for id in [first_id, second_id] {
            app.runtime.entry(id).or_default().generation = Some(generation);
        }
        let emit = |app: &mut Aero, id, role| {
            app.send
                .send((id, generation, Event::Chunk(role, "chunk".into())))
                .unwrap();
            app.events(&ctx);
        };

        emit(&mut app, second_id, Role::Thought);
        assert!(!app.chat_mut(second_id).unwrap().unread);
        emit(&mut app, first_id, Role::Agent);
        assert!(!app.chat_mut(first_id).unwrap().unread);
        emit(&mut app, second_id, Role::Agent);
        assert!(app.chat_mut(second_id).unwrap().unread);

        let saved: State =
            serde_json::from_slice(&serde_json::to_vec(&app.state).unwrap()).unwrap();
        assert!(saved.projects[0].chats[1].unread);
        let mut app = Aero::with_state(&ctx, saved, None, None);
        app.apply(Command::Select(project_id, second_id));

        let render = |app: &mut Aero, focused| {
            let mut input = egui::RawInput::default();
            input.viewports.get_mut(&input.viewport_id).unwrap().focused = Some(focused);
            let _ = ctx.run(input, |ctx| app.layout(ctx));
        };
        render(&mut app, false);
        assert!(app.chat_mut(second_id).unwrap().unread);
        render(&mut app, true);
        assert!(!app.chat_mut(second_id).unwrap().unread);

        render(&mut app, false);
        app.runtime.entry(second_id).or_default().generation = Some(generation);
        emit(&mut app, second_id, Role::Agent);
        assert!(app.chat_mut(second_id).unwrap().unread);
    }

    #[test]
    fn context_usage_is_cleared_only_when_the_reported_model_changes() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let (id, generation) = (Uuid::new_v4(), Uuid::new_v4());
        app.runtime.entry(id).or_default().generation = Some(generation);
        let config = |model: &str| {
            Event::Config(vec![Config {
                id: "model".into(),
                name: "Model".into(),
                current: model.into(),
                choices: Vec::new(),
                category: Some("model".into()),
            }])
        };
        for (event, expected) in [
            (
                Event::ContextUsage {
                    used: 0,
                    size: 8000,
                },
                Some((0, 8000)),
            ),
            (config("first"), Some((0, 8000))),
            (config("first"), Some((0, 8000))),
            (config("second"), None),
            (
                Event::ContextUsage {
                    used: 1200,
                    size: 16000,
                },
                Some((1200, 16000)),
            ),
        ] {
            app.send.send((id, generation, event)).unwrap();
            app.events(&ctx);
            assert_eq!(app.runtime[&id].context_usage, expected);
        }
    }

    #[test]
    fn manual_and_automatic_compaction_start_fresh_without_losing_queued_messages() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let cwd = dunce::canonicalize(dir.path()).unwrap();
        let script = cwd.join("compact.cjs");
        std::fs::write(
            &script,
            r#"
const assert = require('node:assert/strict');
const send = data => console.log(JSON.stringify({jsonrpc:'2.0', ...data}));
require('node:readline').createInterface({input:process.stdin}).on('line', line => {
    const {id, method, params} = JSON.parse(line);
    if (method === 'initialize') {
        return send({id, result:{protocolVersion:1, agentCapabilities:{loadSession:true}}});
    }
    if (method === 'session/new') return send({id, result:{sessionId:'fresh'}});
    assert.equal(method, 'session/prompt');
    assert.equal(params.sessionId, 'fresh');
    assert.match(params.prompt[0].text, /User: Prior request\nAgent: Prior reply/);
    assert.doesNotMatch(params.prompt[0].text, /Queued follow-up/);
    assert.equal(params.prompt.at(-1).text, 'Queued follow-up');
    send({id, result:{stopReason:'end_turn'}});
});
"#,
        )
        .unwrap();
        for manual in [true, false] {
            let mut chat = model::Chat::new(Agent {
                id: "compact-fixture".into(),
                name: "Fixture".into(),
                program: "node".into(),
                args: vec![script.to_string_lossy().into_owned()],
            });
            let id = chat.id;
            chat.session = Some("old".into());
            chat.append(Role::User, "Prior request");
            chat.append(Role::Agent, "Prior reply");
            let mut app = Aero::with_state(
                &ctx,
                State {
                    projects: vec![Project {
                        id: Uuid::new_v4(),
                        path: cwd.clone(),
                        collapsed: false,
                        last_chat: Some(id),
                        chats: vec![chat],
                    }],
                    ..Default::default()
                },
                None,
                None,
            );
            let runtime = app.runtime.entry(id).or_default();
            runtime.context_usage = Some((if manual { 10 } else { 80 }, 100));
            runtime.queued_prompts.push_back((
                Uuid::new_v4(),
                Prompt {
                    text: "Queued follow-up".into(),
                    ..Default::default()
                },
            ));

            if manual {
                app.runtime.get_mut(&id).unwrap().running = true;
                app.apply(Command::Compact(id));
                assert_eq!(app.chat_mut(id).unwrap().session.as_deref(), Some("old"));
                app.runtime.get_mut(&id).unwrap().running = false;
                app.apply(Command::Compact(id));
                assert!(app.chat_mut(id).unwrap().session.is_none());
            }
            app.advance_queue(&ctx, id);
            wait_for(&mut app, &ctx, |app| app.runtime[&id].pending_prompt.is_none());
            let runtime = &app.runtime[&id];
            assert!(runtime.error.is_none(), "{:?}", runtime.error);
            assert!(runtime.queued_prompts.is_empty());
            let chat = app.chat_mut(id).unwrap();
            assert_eq!(chat.session.as_deref(), Some("fresh"));
            assert!(chat.copyable_context().contains("Prior reply"));
        }
    }

    #[test]
    fn first_chat_of_a_new_project_inherits_the_selected_or_last_agent_config() {
        let ctx = Context::default();
        let source_project = Uuid::new_v4();
        let new_project = Uuid::new_v4();
        let mut source = model::Chat::new(model::presets()[1].clone());
        source.config.model = Some("chosen-model".into());
        source.config.options.insert("fast".into(), true.into());
        let expected = source.config.clone();
        let source_id = source.id;
        let mut state = State {
            projects: vec![
                Project {
                    id: source_project,
                    path: PathBuf::from("first"),
                    collapsed: false,
                    last_chat: None,
                    chats: vec![source],
                },
                Project {
                    id: new_project,
                    path: PathBuf::from("second"),
                    collapsed: false,
                    last_chat: None,
                    chats: Vec::new(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(state.select_chat(source_project, source_id), Some(false));
        assert_eq!(state.new_project_chat().config, expected);
        assert!(state.archive_chat(source_project, source_id));
        assert!(state.selected.is_none());
        let state = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();

        let mut app = Aero::with_state(&ctx, state, None, None);
        app.apply(Command::New(new_project));
        let new_id = app.state.selected.unwrap();
        let chat = app.chat_mut(new_id).unwrap();
        assert_eq!(chat.agent.id, "copilot");
        assert_eq!(chat.config, expected);
        assert!(chat.session.is_none());
    }

    #[test]
    fn project_folder_moves_survive_closing_and_reopening_a_workspace() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut app = Aero::with_state(&ctx, State::default(), Some(store), None);
        let first = Uuid::new_v4();
        app.state.save_folder(model::ProjectFolder {
            id: first,
            name: "Work".into(),
            icon: model::FolderIcon::Briefcase,
            color: model::DEFAULT_ACCENT,
            collapsed: false,
            projects: Default::default(),
        });
        app.open_project_path(dir.path().into(), Some(first));
        let project = app.state.active_project.unwrap();
        let chat = app.state.selected.unwrap();
        app.chat_mut(chat).unwrap().draft.text = "Keep this draft".into();
        let mut folder = app.state.folder_for(project).unwrap().clone();
        folder.id = Uuid::new_v4();
        folder.name = "Personal".into();
        folder.icon = model::FolderIcon::House;
        folder.color = [12, 93, 194];
        let second = folder.id;
        app.state.save_folder(folder);
        app.apply(Command::CloseProject(project));
        app.apply(Command::ToggleFolder(second));
        app.persist();
        drop(app);

        let state = Store::open(dir.path()).unwrap().load().unwrap();
        assert!(state.folders[0].projects.is_empty());
        let folder = state.folder_for(project).unwrap();
        assert_eq!(folder.id, second);
        assert_eq!(folder.color, [12, 93, 194]);
        assert!(folder.collapsed && folder.icon == model::FolderIcon::House);
        let mut app = Aero::with_state(&ctx, state, None, None);
        app.apply(Command::OpenProject(dir.path().into()));
        assert!(!app.state.folder_for(project).unwrap().collapsed);
        assert_eq!(app.state.selected, Some(chat));
        assert_eq!(app.chat_mut(chat).unwrap().draft.text, "Keep this draft");
        assert_eq!(app.state.projects[0].path, dunce::canonicalize(dir.path()).unwrap());
    }

    #[test]
    fn recently_closed_projects_survive_reload_and_restore_their_chats() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        let active = dir.path().join("active");
        for path in [&first, &second, &active] {
            std::fs::create_dir(path).unwrap();
            app.apply(Command::OpenProject(path.clone()));
            if path == &first {
                let id = app.state.selected.unwrap();
                app.chat_mut(id).unwrap().title = "Keep this chat".into();
            }
        }
        let first_id = app.state.projects[0].id;
        let first_chat = app.state.projects[0].chats[0].id;
        let second_id = app.state.projects[1].id;
        app.apply(Command::CloseProject(first_id));
        app.apply(Command::CloseProject(second_id));
        assert_eq!(app.state.projects.len(), 1);
        assert!(app.chat_mut(first_chat).is_none());
        let state: State = serde_json::from_slice(&serde_json::to_vec(&app.state).unwrap()).unwrap();
        assert_eq!(
            state.closed_projects.iter().map(|p| p.id).collect::<Vec<_>>(),
            [second_id, first_id],
        );
        let mut app = Aero::with_state(&ctx, state, None, None);

        app.apply(Command::OpenProject(first));
        assert_eq!(app.state.active_project, Some(first_id));
        assert_eq!(app.state.selected, Some(first_chat));
        assert_eq!(app.chat_mut(first_chat).unwrap().title, "Keep this chat");
        assert_eq!(app.state.closed_projects.len(), 1);
        assert_eq!(app.state.closed_projects[0].id, second_id);

        std::fs::remove_dir(&second).unwrap();
        app.apply(Command::OpenProject(second));
        assert!(matches!(app.dialog, Some(Dialog::ProjectUnavailable(_))));
        assert_eq!(app.state.active_project, Some(first_id));
        assert_eq!(app.state.closed_projects[0].id, second_id);
    }

    #[test]
    fn new_chat_inherits_the_last_active_chats_reported_config_after_reload() {
        let ctx = Context::default();
        let project_id = Uuid::new_v4();
        let source = model::Chat::new(model::presets()[1].clone());
        let source_id = source.id;
        let state = State {
            projects: vec![Project {
                id: project_id,
                path: PathBuf::new(),
                collapsed: false,
                last_chat: Some(source_id),
                chats: vec![model::Chat::new(model::presets()[0].clone()), source],
            }],
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        let generation = Uuid::new_v4();
        app.runtime.entry(source_id).or_default().generation = Some(generation);
        app.send
            .send((
                source_id,
                generation,
                Event::Config(vec![
                    Config {
                        id: "provider-model".into(),
                        name: "Model".into(),
                        current: "chosen-model".into(),
                        choices: Vec::new(),
                        category: Some("model".into()),
                    },
                    Config {
                        id: "effort".into(),
                        name: "Reasoning effort".into(),
                        current: "high".into(),
                        choices: vec![("high".into(), "High".into())],
                        category: Some("thought_level".into()),
                    },
                ]),
            ))
            .unwrap();
        app.events(&ctx);
        assert!(app.save_at.is_some());

        let state = serde_json::from_slice(&serde_json::to_vec(&app.state).unwrap()).unwrap();
        let mut app = Aero::with_state(&ctx, state, None, None);
        app.apply(Command::New(project_id));
        let new_id = app.state.selected.unwrap();
        assert_ne!(new_id, source_id);
        let chat = app.chat_mut(new_id).unwrap();
        assert_eq!(chat.agent.id, "copilot");
        assert_eq!(chat.config.model.as_deref(), Some("chosen-model"));
        assert_eq!(chat.config.options["effort"], "high");
        assert!(chat.session.is_none());
    }

    #[test]
    fn opening_new_chats_replaces_only_untouched_chats_in_that_project() {
        let ctx = Context::default();
        let agent = model::presets()[0].clone();
        let new_chat = || model::Chat::new(agent.clone());
        let mut history = new_chat();
        history.append(Role::User, "Previous message");
        let mut attached = new_chat();
        attached.draft.files.push("unavailable.txt".into());
        let mut fork = new_chat();
        fork.handoff = "Previous context".into();
        let draft = new_chat();
        let pending = new_chat();
        let keep = [history.id, attached.id, fork.id, draft.id, pending.id];
        let (draft_id, pending_id) = (draft.id, pending.id);
        let other = new_chat();
        let other_id = other.id;
        let project_id = Uuid::new_v4();
        let state = State {
            projects: vec![
                Project {
                    id: project_id,
                    path: "project".into(),
                    collapsed: false,
                    last_chat: None,
                    chats: vec![history, attached, fork, draft, pending],
                },
                Project {
                    id: Uuid::new_v4(),
                    path: "other".into(),
                    collapsed: false,
                    last_chat: Some(other_id),
                    chats: vec![other],
                },
            ],
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        app.drafts.entry(draft_id).or_default().prompt.text = "Unsent".into();
        app.runtime.entry(pending_id).or_default().pending_prompt = Some(Prompt {
            text: "Waiting for connection".into(),
            ..Default::default()
        });

        app.apply(Command::New(project_id));
        let first = app.state.selected.unwrap();
        app.runtime.entry(first).or_default().connecting = true;
        app.drafts.entry(first).or_default();
        app.apply(Command::New(project_id));
        let second = app.state.selected.unwrap();

        assert_ne!(first, second);
        let project = &app.state.projects[0];
        assert_eq!(project.last_chat, Some(second));
        assert_eq!(project.chats[0].id, second);
        assert!(project.chats.iter().skip(1).map(|chat| chat.id).eq(keep));
        assert_eq!(app.state.projects[1].chats[0].id, other_id);
        assert!(!app.runtime.contains_key(&first));
        assert!(!app.drafts.contains_key(&first));
    }

    #[test]
    fn switching_chats_removes_only_the_previously_selected_untouched_chat() {
        let ctx = Context::default();
        let mut history = model::Chat::new(model::presets()[0].clone());
        history.append(Role::User, "Previous message");
        let history_id = history.id;
        let project_id = Uuid::new_v4();
        let state = State {
            projects: vec![Project {
                id: project_id,
                path: PathBuf::new(),
                collapsed: false,
                last_chat: Some(history_id),
                chats: vec![history],
            }],
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        app.apply(Command::New(project_id));
        let draft_id = app.state.selected.unwrap();
        app.drafts.entry(draft_id).or_default().prompt.text = "Unsent".into();
        app.apply(Command::Select(project_id, history_id));
        assert!(app.chat_mut(draft_id).is_some());
        assert_eq!(app.drafts[&draft_id].prompt.text, "Unsent");

        app.apply(Command::New(project_id));
        let empty_id = app.state.selected.unwrap();
        app.runtime.entry(empty_id).or_default().connecting = true;
        app.drafts.entry(empty_id).or_default();
        app.apply(Command::Select(project_id, empty_id));
        app.apply(Command::Select(project_id, Uuid::new_v4()));
        assert_eq!(app.state.selected, Some(empty_id));
        assert!(app.chat_mut(empty_id).is_some());

        app.apply(Command::Select(project_id, history_id));
        assert_eq!(app.state.selected, Some(history_id));
        let project = &app.state.projects[0];
        assert_eq!(project.last_chat, Some(history_id));
        assert!(
            project
                .chats
                .iter()
                .map(|chat| chat.id)
                .eq([draft_id, history_id])
        );
        assert!(!app.runtime.contains_key(&empty_id));
        assert!(!app.drafts.contains_key(&empty_id));
    }

    #[test]
    fn archiving_interrupts_a_background_connection_but_not_a_submitted_prompt() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        app.apply(Command::OpenProject(dir.path().into()));
        let project = app.state.active_project.unwrap();
        let id = app.state.selected.unwrap();
        let chat = app.chat_mut(id).unwrap();
        chat.title = "Existing chat".into();
        chat.session = Some("saved".into());
        chat.agent = Agent {
            id: "waiting".into(),
            name: "Waiting".into(),
            program: "node".into(),
            args: vec!["-e".into(), "process.stdin.resume()".into()],
        };
        app.fill_composer("Keep this draft".into());
        app.auto_connect_selected(&ctx);
        let generation = app.runtime[&id].generation.unwrap();

        app.apply(Command::Archive(project, id));
        assert!(app.chat_mut(id).unwrap().archived);
        let (source, attempt, event) = app.receive.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((source, attempt), (id, generation));
        assert!(matches!(event, Event::Disconnected(None)));
        app.send.send((id, generation, Event::Session("late".into()))).unwrap();
        app.events(&ctx);
        assert_eq!(app.chat_mut(id).unwrap().session.as_deref(), Some("saved"));

        app.apply(Command::Select(project, id));
        app.auto_connect_selected(&ctx);
        assert_ne!(app.runtime[&id].generation.unwrap(), generation);
        assert_eq!(app.drafts[&id].prompt.text, "Keep this draft");
        app.submit(&ctx, id, dir.path().into());
        app.apply(Command::Archive(project, id));
        assert!(!app.chat_mut(id).unwrap().archived);
        assert_eq!(app.runtime[&id].pending_prompt.as_ref().unwrap().text, "Keep this draft");
    }

    #[test]
    fn automatically_attempts_only_the_selected_chat_and_does_not_loop_on_failure() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("missing");
        let [agent, replacement, ..] = model::presets();
        let first = model::Chat::new(agent.clone());
        let mut second = model::Chat::new(agent);
        second.title = "Existing title".into();
        let (first_id, second_id) = (first.id, second.id);
        let project_id = Uuid::new_v4();
        let state = State {
            projects: vec![Project {
                id: project_id,
                path: cwd.clone(),
                collapsed: false,
                last_chat: Some(first_id),
                chats: vec![first, second],
            }],
            selected: Some(first_id),
            active_project: Some(project_id),
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);

        app.auto_connect_selected(&ctx);
        assert!(app.runtime[&first_id].connecting);
        assert!(!app.runtime[&first_id].has_feedback());
        wait_for(&mut app, &ctx, |app| app.runtime[&first_id].error.is_some());
        assert!(app.runtime[&first_id].error.is_some());
        assert!(!app.runtime.contains_key(&second_id));

        let runtime = app.runtime.get_mut(&first_id).unwrap();
        runtime.error.take();
        app.auto_connect_selected(&ctx);
        assert!(app.runtime[&first_id].error.is_none());
        assert!(app.connect_chat(&ctx, first_id, cwd.clone()));
        wait_for(&mut app, &ctx, |app| app.runtime[&first_id].error.is_some());

        let mut runtime = app.runtime.remove(&first_id).unwrap();
        assert!(runtime.select_agent(app.chat_mut(first_id).unwrap(), replacement));
        app.runtime.insert(first_id, runtime);
        app.auto_connect_selected(&ctx);
        wait_for(&mut app, &ctx, |app| app.runtime[&first_id].error.is_some());

        app.apply(Command::Select(project_id, second_id));
        app.auto_connect_selected(&ctx);
        app.drafts.entry(second_id).or_default().prompt.text = "recover me".into();
        app.submit(&ctx, second_id, cwd);
        wait_for(&mut app, &ctx, |app| {
            app.runtime[&second_id].error.is_some()
        });
        assert_eq!(
            app.runtime[&second_id].failed_prompt.as_ref().unwrap().text,
            "recover me"
        );
    }

    #[test]
    fn submits_while_connecting_and_drains_follow_ups_in_order() {
        exercise_message_queue(None);
    }

    #[test]
    fn send_now_interrupts_the_current_turn_and_prioritizes_the_selected_message() {
        exercise_message_queue(Some(true));
    }

    #[test]
    fn send_now_prioritizes_the_selected_message_while_connecting() {
        exercise_message_queue(Some(false));
    }

    fn exercise_message_queue(send_now: Option<bool>) {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("agent.cjs");
        std::fs::write(
            &script,
            r#"
const assert = require('node:assert/strict');
let ready = false;
let active;
const mode = process.argv[2];
const expected = mode === 'fifo'
    ? ['first prompt', 'second prompt', 'third prompt']
    : ['first prompt', 'third prompt', 'second prompt'];
const reply = (id, result) => console.log(JSON.stringify({jsonrpc:'2.0', id, result}));
require('node:readline').createInterface({input:process.stdin}).on('line', line => {
    const {id, method, params} = JSON.parse(line);
    if (method === 'initialize') return reply(id, {protocolVersion:1});
    if (method === 'session/new') {
        ready = true;
        return reply(id, {sessionId:'ready'});
    }
    if (method === 'session/cancel') {
        assert.equal(mode, 'interrupt');
        assert.ok(active);
        assert.equal(params.sessionId, 'ready');
        return reply(active, {stopReason:'cancelled'});
    }
    assert.equal(method, 'session/prompt');
    assert.ok(ready && expected.length > 0);
    assert.equal(params.sessionId, 'ready');
    const text = expected.shift();
    assert.deepEqual(params.prompt, [{type:'text', text}]);
    if (mode === 'interrupt' && text === 'first prompt') {
        active = id;
        return;
    }
    console.log(JSON.stringify({jsonrpc:'2.0', method:'session/update', params:{
        sessionId:'ready', update:{sessionUpdate:'agent_message_chunk', content:{type:'text', text}}
    }}));
    reply(id, {stopReason:'end_turn'});
});
"#,
        )
        .unwrap();
        let agent = Agent {
            id: "mock".into(),
            name: "Mock".into(),
            program: "node".into(),
            args: vec![
                dunce::canonicalize(script)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                match send_now {
                    Some(true) => "interrupt",
                    Some(false) => "next",
                    None => "fifo",
                }.into(),
            ],
        };
        let mut chat = model::Chat::new(agent);
        chat.title = "Existing title".into();
        let id = chat.id;
        let cwd = dunce::canonicalize(dir.path()).unwrap();
        let state = State {
            selected: Some(id),
            projects: vec![Project {
                id: Uuid::new_v4(),
                path: cwd.clone(),
                collapsed: false,
                last_chat: Some(id),
                chats: vec![chat],
            }],
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        let generation = Uuid::new_v4();
        let connection = acp::connect(
            Launch {
                id,
                generation,
                cwd: cwd.clone(),
                data_dir: dir.path().to_owned(),
                agent: app.chat_mut(id).unwrap().agent.clone(),
                saved: None,
                import_history: false,
                config: Default::default(),
                context: String::new(),
                turbo: false,
            },
            app.send.clone(),
            ctx.clone(),
        );
        app.runtime.insert(
            id,
            Runtime {
                generation: Some(generation),
                connection: Some(connection),
                connection_attempted: true,
                connecting: true,
                ..Default::default()
            },
        );
        app.drafts.entry(id).or_default().prompt.text = "first prompt".into();
        app.submit(&ctx, id, cwd.clone());
        assert!(app.runtime[&id].connecting);
        assert!(!app.runtime[&id].running);
        assert_eq!(
            app.runtime[&id].pending_prompt.as_ref().unwrap().text,
            "first prompt"
        );

        for text in ["second prompt", "third prompt"] {
            app.drafts.entry(id).or_default().prompt.text = text.into();
            app.submit(&ctx, id, cwd.clone());
            assert!(!app.drafts.contains_key(&id));
        }
        assert_eq!(app.runtime[&id].queued_prompts.len(), 2);
        assert_eq!(app.chat_mut(id).unwrap().items.len(), 1);
        app.drafts.entry(id).or_default().prompt.text = "Unsent draft".into();
        if let Some(interrupt) = send_now {
            if interrupt {
                wait_for(&mut app, &ctx, |app| app.runtime[&id].running);
            }
            let queued = app.runtime[&id].queued_prompts.back().unwrap().0;
            app.send_queued_now(&ctx, id, queued);
            assert_eq!(app.runtime[&id].queued_prompts.front().unwrap().0, queued);
            assert_eq!(app.runtime[&id].cancelling, interrupt);
        }

        wait_for(&mut app, &ctx, |app| {
            app.runtime[&id].pending_prompt.is_none()
        });
        assert!(
            app.runtime[&id].error.is_none(),
            "{:?}",
            app.runtime[&id].error
        );
        assert!(app.runtime[&id].connection.is_some());
        assert!(app.runtime[&id].queued_prompts.is_empty());
        assert_eq!(app.drafts[&id].prompt.text, "Unsent draft");
        let chat = app.chat_mut(id).unwrap();
        let messages: Vec<_> = chat
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text {
                    role: Role::User,
                    text,
                    ..
                } => Some(("user", text.as_str())),
                Item::Text {
                    role: Role::Agent,
                    text,
                    ..
                } => Some(("agent", text.as_str())),
                _ => None,
            })
            .collect();
        let mut expected = vec![("user", "first prompt")];
        if send_now != Some(true) {
            expected.push(("agent", "first prompt"));
        }
        let remaining = if send_now.is_some() {
            ["third prompt", "second prompt"]
        } else {
            ["second prompt", "third prompt"]
        };
        for text in remaining {
            expected.extend([("user", text), ("agent", text)]);
        }
        assert_eq!(messages, expected);
    }
}
