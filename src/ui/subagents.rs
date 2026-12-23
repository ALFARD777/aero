use super::{Aero, Runtime, chrome::*, conversation};
use crate::{
    acp::{self, Action},
    locale::tr,
    model::{Step, Tool},
};
use eframe::egui::{self, Align, Context, Frame, Layout, Rect, RichText, Ui, pos2, vec2};
use serde_json::Value;

#[derive(Default)]
pub(super) struct Subagents {
    children: Vec<Child>,
    selected: usize,
    open: bool,
    pub(super) messages: Messages,
}

#[derive(Default)]
struct Child {
    id: String,
    depth: usize,
    title: Option<String>,
    description: Option<String>,
    state: Value,
    can_cancel: bool,
    stopping: bool,
    messages: Messages,
    tools: Vec<Tool>,
    plan: Vec<Step>,
}

impl Child {
    fn name(&self) -> &str {
        self.title
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or(tr("Субагент", "Subagent"))
    }

    fn state(&self) -> &str {
        self.state["state"].as_str().unwrap_or_default()
    }

    fn status(&self, permission: bool) -> (&'static str, egui::Color32) {
        if self.stopping {
            return (tr("Остановка…", "Stopping…"), quiet_color());
        }
        if permission || self.state() == "requires_action" {
            return (
                tr("Требуется действие", "Needs input"),
                egui::Color32::from_rgb(240, 197, 118),
            );
        }
        match (self.state(), self.state["stopReason"].as_str()) {
            ("running", _) => (tr("Работает", "Working"), mint()),
            ("idle", Some("end_turn")) => (tr("Завершил работу", "Finished"), mint()),
            ("idle", Some("cancelled")) => (tr("Остановлен", "Stopped"), quiet_color()),
            ("idle", Some("error" | "refusal")) => {
                (tr("Не завершил задачу", "Did not finish"), red_color())
            }
            ("idle", Some("max_tokens" | "max_turn_requests")) => {
                (tr("Достиг лимита", "Reached limit"), red_color())
            }
            ("idle", _) => (tr("Не выполняет задачу", "Idle"), quiet_color()),
            _ => (tr("Статус неизвестен", "Status unknown"), quiet_color()),
        }
    }
}

#[derive(Default)]
pub(super) struct Messages(Vec<Message>);

#[derive(Default)]
struct Message {
    kind: MessageKind,
    id: Option<String>,
    sender: Option<String>,
    recipient: Option<String>,
    text: String,
}

#[derive(Default, PartialEq, Eq)]
enum MessageKind {
    #[default]
    Directed,
    Answer,
}

impl Messages {
    pub(super) fn update(&mut self, update: &Value) {
        let kind = if update["sessionUpdate"] == "agent_message_chunk" {
            MessageKind::Answer
        } else {
            MessageKind::Directed
        };
        let id = update["messageId"].as_str();
        if kind == MessageKind::Directed && id.is_none() {
            return;
        }
        let index = if id.is_some() {
            self.0
                .iter()
                .position(|message| message.kind == kind && message.id.as_deref() == id)
        } else {
            self.0
                .last()
                .filter(|message| message.kind == kind && message.id.is_none())
                .map(|_| self.0.len() - 1)
        };
        let message = if let Some(index) = index {
            &mut self.0[index]
        } else {
            self.0.push(Message {
                kind,
                id: id.map(str::to_owned),
                ..Default::default()
            });
            self.0.last_mut().unwrap()
        };
        patch_text(&mut message.sender, update, "senderSessionId");
        patch_text(&mut message.recipient, update, "recipientSessionId");
        if let Some(content) = update.get("content") {
            if update["sessionUpdate"] == "session_message" {
                message.text = content
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(content_text)
                    .collect::<Vec<_>>()
                    .join("\n");
            } else if let Some(text) = content_text(content) {
                message.text.push_str(text);
            }
        }
    }

    fn visible(&self) -> bool {
        self.0.iter().any(|message| !message.text.is_empty())
    }
}

fn content_text(content: &Value) -> Option<&str> {
    match content["type"].as_str()? {
        "text" => content["text"].as_str(),
        "resource" => content["resource"]["text"].as_str(),
        _ => None,
    }
}

fn patch_text(target: &mut Option<String>, patch: &Value, key: &str) {
    if let Some(value) = patch.get(key) {
        *target = value.as_str().map(str::to_owned);
    }
}

impl Subagents {
    pub(super) fn announce(&mut self, parent: Option<&str>, update: &Value) -> bool {
        let Some(id) = update["sessionId"].as_str() else {
            return false;
        };
        let child = if let Some(index) = self.children.iter().position(|child| child.id == id) {
            &mut self.children[index]
        } else {
            let (index, depth) = parent
                .and_then(|parent| self.children.iter().position(|child| child.id == parent))
                .map_or((self.children.len(), 0), |parent| {
                    let depth = self.children[parent].depth + 1;
                    let index = parent
                        + 1
                        + self.children[parent + 1..]
                            .iter()
                            .take_while(|child| child.depth >= depth)
                            .count();
                    (index, depth)
                });
            if self.children.is_empty() {
                self.open = true;
            } else if index <= self.selected {
                self.selected += 1;
            }
            self.children.insert(
                index,
                Child {
                    id: id.into(),
                    depth,
                    ..Default::default()
                },
            );
            &mut self.children[index]
        };
        let was_working = matches!(child.state(), "running" | "requires_action");
        patch_text(&mut child.title, update, "title");
        patch_text(&mut child.description, update, "description");
        if let Some(state) = update.get("state") {
            child.state = state.clone();
            if !matches!(child.state(), "running" | "requires_action") {
                child.stopping = false;
            }
            if child.state() == "idle" && child.state["stopReason"] == "cancelled" {
                for tool in &mut child.tools {
                    if matches!(tool.status.as_str(), "pending" | "in_progress") {
                        tool.status = "cancelled".into();
                    }
                }
            }
        }
        if let Some(capabilities) = update.get("capabilities") {
            child.can_cancel = capabilities["cancel"].is_object();
            if !child.can_cancel {
                child.stopping = false;
            }
        }
        was_working && child.state() == "idle" && child.state["stopReason"] == "end_turn"
    }

    pub(super) fn update(&mut self, id: &str, update: &Value) {
        let Some(child) = self.children.iter_mut().find(|child| child.id == id) else {
            return;
        };
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk" | "session_message" | "session_message_chunk") => {
                child.messages.update(update);
            }
            Some("tool_call" | "tool_call_update") => {
                let Some(id) = update["toolCallId"].as_str() else {
                    return;
                };
                let tool = if let Some(index) = child.tools.iter().position(|tool| tool.id == id) {
                    &mut child.tools[index]
                } else {
                    child.tools.push(Tool {
                        id: id.into(),
                        ..Default::default()
                    });
                    child.tools.last_mut().unwrap()
                };
                if let Some(title) = update["title"].as_str() {
                    tool.title = title.into();
                }
                if let Some(status) = update["status"].as_str() {
                    tool.status = status.into();
                }
                if let Some(content) = update.get("content") {
                    tool.content = acp::tool_content(content);
                }
            }
            Some("plan") => {
                if let Ok(plan) = serde_json::from_value(update["entries"].clone()) {
                    child.plan = plan;
                }
            }
            _ => {}
        }
    }

    pub(super) fn show(&mut self, id: &str) {
        if let Some(index) = self.children.iter().position(|child| child.id == id) {
            self.selected = index;
            self.open = true;
        }
    }

    pub(super) fn working(&self) -> bool {
        self.children
            .iter()
            .any(|child| matches!(child.state(), "running" | "requires_action"))
    }

    pub(super) fn disconnect(&mut self) {
        for child in &mut self.children {
            if matches!(child.state(), "running" | "requires_action") {
                child.state = Value::Null;
            }
            child.can_cancel = false;
            child.stopping = false;
        }
    }

    fn participant(&self, id: &str, root: Option<&str>) -> &str {
        if Some(id) == root {
            tr("Главный агент", "Main agent")
        } else {
            self.children
                .iter()
                .find(|child| child.id == id)
                .map(Child::name)
                .unwrap_or(tr("Другая сессия", "Another session"))
        }
    }

    fn transcript(
        &self,
        ui: &mut Ui,
        messages: &Messages,
        session: Option<&str>,
        root: Option<&str>,
    ) {
        for message in messages.0.iter().filter(|message| !message.text.is_empty()) {
            let label = if message.kind == MessageKind::Answer {
                tr("Ответ", "Reply").into()
            } else if let Some(sender) = message
                .sender
                .as_deref()
                .filter(|sender| Some(*sender) != session)
            {
                format!("{} {}", tr("От:", "From:"), self.participant(sender, root))
            } else if let Some(recipient) = message
                .recipient
                .as_deref()
                .filter(|recipient| Some(*recipient) != session)
            {
                format!(
                    "{} {}",
                    tr("Кому:", "To:"),
                    self.participant(recipient, root)
                )
            } else {
                tr("Сообщение между агентами", "Inter-agent message").into()
            };
            ui.label(RichText::new(label).small().color(quiet_color()));
            ui.add(egui::Label::new(&message.text).wrap().selectable(true));
            ui.add_space(8.0);
        }
    }
}

impl Aero {
    pub(super) fn subagent_toggle(&mut self, ui: &mut Ui, id: uuid::Uuid) {
        if let Some(runtime) = self.runtime.get_mut(&id)
            && !runtime.subagents.children.is_empty()
            && icon_toggle(
                ui,
                Icon::Branches,
                tr("Субагенты", "Subagents"),
                super::chrome::CONTROL_HEIGHT,
                runtime.subagents.open,
            )
            .clicked()
        {
            runtime.subagents.open = !runtime.subagents.open;
        }
    }

    pub(super) fn subagent_panel(&mut self, ctx: &Context) {
        let id = self.state.selected;
        let runtime = id.and_then(|id| self.runtime.get_mut(&id));
        let open = runtime
            .as_ref()
            .is_some_and(|runtime| runtime.subagents.open);
        let motion = animations_enabled();
        let progress = ctx.animate_bool_with_time(
            egui::Id::new(("subagent-panel", id)),
            open,
            if motion { 0.22 } else { 0.0 },
        );
        let Some(runtime) = runtime.filter(|r| !r.subagents.children.is_empty() && progress > 0.0)
        else {
            return;
        };
        let available = ctx.available_rect();
        if available.width() < 80.0 || available.height() < 115.0 {
            return;
        }
        let width = 300.0_f32.min(available.width() * 0.84);
        let revealed = width * (1.0 - (1.0 - progress).powi(3));
        let root = self
            .state
            .chat_groups()
            .flat_map(|project| &project.chats)
            .find(|chat| Some(chat.id) == id)
            .and_then(|chat| chat.session.as_deref());
        let mut contents = |ui: &mut Ui| {
            let visible = ui.max_rect();
            ui.painter().rect_filled(visible, 0, side_color());
            ui.painter().vline(
                visible.left(),
                visible.y_range(),
                egui::Stroke::new(1.0_f32, line_color()),
            );
            let inset = Rect::from_min_max(
                visible.min + vec2(13.0, 10.0),
                pos2(visible.left() + width - 13.0, visible.bottom() - 12.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inset));
            child.shrink_clip_rect(visible);
            if !open || progress < 1.0 {
                child.disable();
                child.set_opacity(progress.max(0.35));
            }
            render_panel(&mut child, runtime, root, motion);
        };
        if available.width() >= 615.0 {
            egui::SidePanel::right("subagent-dock")
                .resizable(false)
                .exact_width(revealed)
                .frame(Frame::new())
                .show_separator_line(false)
                .show(ctx, contents);
        } else {
            let top = available.top() + 52.0;
            egui::Area::new(egui::Id::new("subagent-overlay"))
                .order(egui::Order::Foreground)
                .constrain(false)
                .fixed_pos(pos2(available.right() - revealed, top))
                .show(ctx, |ui| {
                    ui.set_max_size(vec2(revealed, available.bottom() - top));
                    ui.set_min_size(vec2(revealed, available.bottom() - top));
                    contents(ui);
                });
        }
    }
}

fn render_panel(ui: &mut Ui, runtime: &mut Runtime, root: Option<&str>, motion: bool) {
    let subagents = &mut runtime.subagents;
    ui.horizontal(|ui| {
        ui.label(semibold(tr("Субагенты", "Subagents")).size(16.0));
        ui.label(
            RichText::new(subagents.children.len().to_string())
                .small()
                .color(quiet_color()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon(
                ui,
                Icon::Close,
                tr("Скрыть субагентов", "Hide subagents"),
                28.0,
            )
            .clicked()
            {
                subagents.open = false;
            }
        });
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt(("subagent-list", root))
        .max_height((ui.available_height() * 0.34).clamp(64.0, 180.0))
        .show(ui, |ui| {
            for (index, child) in subagents.children.iter().enumerate() {
                let selected = subagents.selected == index;
                let waiting = runtime
                    .permissions
                    .iter()
                    .any(|request| request.child.as_deref() == Some(&child.id));
                let (status, color) = child.status(waiting);
                ui.push_id(&child.id, |ui| {
                    ui.horizontal(|ui| {
                        let (branch, _) = ui.allocate_exact_size(
                            vec2(12.0 + child.depth.min(5) as f32 * 6.0, 32.0),
                            egui::Sense::hover(),
                        );
                        let row = ui.add_sized(
                            [ui.available_width(), 32.0],
                            egui::Button::new(RichText::new(child.name()).color(text_color()))
                                .truncate()
                                .selected(selected),
                        );
                        let focus = ui.ctx().animate_bool_with_time(
                            row.id.with("status"),
                            selected,
                            if motion { 0.16 } else { 0.0 },
                        );
                        let y = branch.center().y;
                        let x = branch.right() - 3.0;
                        if child.depth > 0 {
                            ui.painter().line_segment(
                                [pos2(branch.left(), y), pos2(x - 3.0, y)],
                                egui::Stroke::new(1.0_f32, line_color()),
                            );
                        }
                        ui.painter().circle_filled(pos2(x, y), 2.5 + focus, color);
                        if row
                            .on_hover_text(format!("{}\n{status}", child.name()))
                            .clicked()
                        {
                            subagents.selected = index;
                        }
                    })
                });
            }
        });
    ui.separator();
    let child = &mut subagents.children[subagents.selected];
    let waiting = runtime
        .permissions
        .iter()
        .any(|request| request.child.as_deref() == Some(&child.id));
    let (status, color) = child.status(waiting);
    ui.horizontal(|ui| {
        if motion && child.state() == "running" && !waiting && !child.stopping {
            ui.add(egui::Spinner::new().size(12.0).color(color));
        }
        ui.colored_label(color, status);
        if child.can_cancel
            && let Some(connection) = &runtime.connection
        {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!child.stopping, |ui| {
                    if icon(
                        ui,
                        Icon::Stop,
                        tr("Остановить субагента", "Stop subagent"),
                        26.0,
                    )
                    .clicked()
                        && connection.send(Action::CancelChild(child.id.clone()))
                    {
                        child.stopping = true;
                    }
                });
            });
        }
    });
    let child = &subagents.children[subagents.selected];
    egui::ScrollArea::vertical()
        .id_salt(("subagent-details", root, &child.id))
        .show(ui, |ui| {
            if let Some(description) = &child.description {
                ui.label(RichText::new(description).color(quiet_color()));
            }
            if let Some(error) = child.state["error"]["message"].as_str() {
                ui.colored_label(red_color(), error);
            }
            for request in &runtime.permissions {
                if request.child.as_deref() == Some(&child.id) {
                    conversation::permission_card(ui, runtime.connection.as_ref(), request);
                }
            }
            if !child.plan.is_empty() {
                egui::CollapsingHeader::new(tr("План", "Plan"))
                    .icon(disclosure_chevron)
                    .show(ui, |ui| {
                        for step in &child.plan {
                            ui.horizontal_wrapped(|ui| {
                                status_mark(ui, &step.status);
                                ui.label(&step.content);
                            });
                        }
                    });
            }
            if !child.tools.is_empty() {
                egui::CollapsingHeader::new(tr("Действия", "Actions"))
                    .icon(disclosure_chevron)
                    .show(ui, |ui| {
                        for tool in &child.tools {
                            ui.horizontal_wrapped(|ui| {
                                if motion && child.state() == "running" {
                                    status_mark(ui, &tool.status);
                                } else if matches!(
                                    tool.status.as_str(),
                                    "completed" | "failed" | "cancelled"
                                ) {
                                    status_mark(ui, &tool.status);
                                }
                                ui.label(&tool.title);
                            });
                        }
                    });
            }
            if child.messages.visible() {
                ui.add_space(6.0);
                subagents.transcript(ui, &child.messages, Some(&child.id), root);
            } else {
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Сообщений пока нет", "No messages yet")).color(quiet_color()));
            }
        });
}

pub(super) fn root_messages(ui: &mut Ui, runtime: &Runtime, root: Option<&str>) {
    let subagents = &runtime.subagents;
    if subagents.messages.visible() {
        egui::CollapsingHeader::new(tr("Сообщения между агентами", "Messages between agents"))
            .icon(disclosure_chevron)
            .show(ui, |ui| {
                subagents.transcript(ui, &subagents.messages, root, root)
            });
    }
}

pub(super) fn animations_enabled() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut enabled = 1_i32;
        // SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL to the provided pointer.
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            );
        }
        enabled != 0
    }
    #[cfg(not(windows))]
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chat, Project, State, presets};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn keeps_nested_agents_grouped_and_does_not_invent_an_outcome() {
        let mut state = Subagents::default();
        state.announce(None, &json!({"sessionId":"first","title":"First"}));
        state.announce(None, &json!({"sessionId":"second","title":"Second"}));
        assert!(state.open);
        state.show("second");
        state.open = false;
        state.announce(
            Some("first"),
            &json!({
                "sessionId":"nested","state":{"state":"running"},"capabilities":{"cancel":{}}
            }),
        );
        assert_eq!(state.children[1].id, "nested");
        assert_eq!(state.children[1].depth, 1);
        assert_eq!(state.children[state.selected].id, "second");
        assert!(!state.open);
        assert!(state.working());
        state.disconnect();
        assert!(!state.working());
        assert_eq!(state.children[1].state(), "");
        assert!(!state.children[1].can_cancel);
    }

    #[test]
    fn renders_child_messages_in_the_dock_and_in_the_narrow_overlay() {
        for width in [460.0, 800.0] {
            let ctx = Context::default();
            let mut chat = Chat::new(presets()[0].clone());
            chat.session = Some("root".into());
            let id = chat.id;
            let state = State {
                selected: Some(id),
                projects: vec![Project {
                    id: Uuid::new_v4(),
                    path: "project".into(),
                    collapsed: false,
                    last_chat: Some(id),
                    chats: vec![chat],
                }],
                ..Default::default()
            };
            let mut app = Aero::with_state(&ctx, state, None, None);
            let subagents = &mut app.runtime.entry(id).or_default().subagents;
            subagents.announce(None, &json!({"sessionId":"child","title":"Worker"}));
            for text in ["Child ", "response"] {
                subagents.update(
                    "child",
                    &json!({
                        "sessionUpdate":"agent_message_chunk","messageId":"reply",
                        "content":{"type":"text","text":text}
                    }),
                );
            }
            let mut remaining = 0.0;
            let mut output = None;
            for frame in 0..3 {
                output = Some(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 480.0))),
                        time: Some(frame as f64 * 0.25),
                        ..Default::default()
                    },
                    |ctx| {
                        app.subagent_panel(ctx);
                        remaining = ctx.available_rect().width();
                    },
                ));
            }
            assert_eq!(remaining, if width > 615.0 { width - 300.0 } else { width });
            assert!(output.unwrap().shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.text() == "Child response"
                        && shape.clip_rect.contains(text.pos))
            }));
        }
    }
}
