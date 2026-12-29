use super::{
    AccountQuota, Aero, Command, Draft, Runtime, chrome::*,
    menu::{self, Placement},
};
use crate::{
    acp::{self, Action},
    attachment::{Attachment, AttachmentMode, Prompt, inline_files},
    locale::tr,
    model::{self, Chat, Item, Role, ToolContent},
    quota::Provider,
};
use eframe::egui::{
    self, Align, Button, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, Stroke, Ui,
    text::{CCursor, CCursorRange, LayoutJob},
    vec2,
    widgets::text_edit::TextEditOutput,
};
use egui_commonmark::CommonMarkCache;
use std::{collections::HashMap, path::Path};
use uuid::Uuid;

const CHAT_WIDTH: f32 = 720.0;
const USER_MESSAGE_WIDTH: f32 = 580.0;
const TOOL_DISCLOSURE_GUTTER: i8 = 20;
const TRANSCRIPT_MARGIN_Y: i8 = 22;
const PROMPT_RAIL_WIDTH: f32 = 30.0;

#[derive(Default)]
pub(super) struct TranscriptLayout {
    pub(super) jump: Option<(Uuid, usize)>,
    edit: Option<usize>,
    gap: Option<f32>,
    geometry: Option<(Uuid, f32, f32)>,
    messages: Vec<Option<MeasuredRow>>,
    current_prompt: Option<(Uuid, usize)>,
}

impl TranscriptLayout {
    pub(super) fn invalidate(&mut self, id: Uuid) {
        if self.geometry.is_some_and(|(chat, ..)| chat == id) {
            *self = Self::default();
        }
    }
}

#[derive(Clone, Copy)]
struct MeasuredRow {
    text: Option<(Role, usize)>,
    end: usize,
    size: egui::Vec2,
}

enum ComposerAction {
    Connect,
    Send,
    ResumeQueue,
    SendQueued(Uuid),
}

pub(super) struct QueueEdit {
    id: Uuid,
    editor: InlineEditor,
    focus: bool,
    pub(super) resume: bool,
}

impl QueueEdit {
    pub(super) fn id(&self) -> Uuid {
        self.id
    }
}

impl Aero {
    pub(super) fn fill_composer(&mut self, text: String) {
        if let Some(id) = self.state.selected {
            let draft = self.drafts.entry(id).or_default();
            draft.prompt.text = text;
            draft.editor = None;
            let record = draft.record();
            if let Some(chat) = self.chat_mut(id) {
                chat.draft = record;
            }
            self.changed();
        } else {
            self.start_message = text;
        }
        self.focus_input = true;
    }

    pub(super) fn conversation(&mut self, ui: &mut Ui) {
        self.dictation.bind(self.state.selected);
        let ctx = ui.ctx().clone();
        let selected = self.state.chat_groups().find_map(|project| {
            let chat = project
                .chats
                .iter()
                .find(|chat| Some(chat.id) == self.state.selected)?;
            Some((
                project.id,
                self.state.group_name(project),
                project.path.clone(),
                chat.id,
                chat.display_title().to_owned(),
                Provider::for_agent(&chat.agent),
                chat.items.is_empty() && chat.handoff.is_empty(),
            ))
        });
        let header = selected.as_ref().map(|(project, name, _, id, title, provider, _)| {
            (*project, *id, name.as_str(), title.as_str(), *provider)
        });
        if let Some(command) = self.header(ui, header) {
            self.apply(command);
            ctx.request_repaint();
            return;
        }

        if let Some(error) = &self.storage_error {
            Frame::new()
                .fill(well_color())
                .inner_margin(Margin::symmetric(20, 8))
                .show(ui, |ui| {
                    ui.colored_label(red_color(), error);
                });
        }

        let Some((_, _, cwd, id, _, _, empty)) = selected else {
            self.start_screen(ui);
            return;
        };

        self.mark_chat_read(&ctx, id);
        let available = ui.available_rect_before_wrap();
        let fresh = empty && self.runtime.get(&id).is_none_or(|runtime| !runtime.has_feedback());
        let mut action = None;
        let panel = egui::TopBottomPanel::bottom("compose")
            .default_height(110.0)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin {
                left: 24,
                right: 24,
                top: 8,
                bottom: 22,
            }))
            .show_inside(ui, |ui| {
                let top = ui.cursor().top();
                centered(ui, CHAT_WIDTH, 0, |ui| {
                    action = self.composer(ui, id, &cwd, available.height())
                });
                if fresh {
                    let height = ui.cursor().top() - top;
                    let space = ((available.height() - height - 128.0) * 0.5).max(0.0);
                    if space >= 64.0 && !self.dictation.active() && self.drafts.get(&id).is_some_and(|draft| {
                        draft.prompt.is_empty() && draft.unavailable.is_empty()
                    }) {
                        ui.add_space(6.0);
                        if let Some(prompt) = starters(ui) {
                            self.fill_composer(prompt.to_owned());
                        }
                    }
                    ui.add_space((space - (ui.cursor().top() - top - height)).max(0.0));
                }
            });
        if (panel.response.rect.bottom() - available.bottom()).abs() > 1.0
            && panel.response.rect.height() < available.height()
        {
            ctx.request_repaint();
        }
        match action {
            Some(ComposerAction::Send) => self.submit(&ctx, id, cwd.clone()),
            Some(ComposerAction::ResumeQueue) => self.advance_queue(&ctx, id),
            Some(ComposerAction::SendQueued(queued)) => self.send_queued_now(&ctx, id, queued),
            Some(ComposerAction::Connect) => {
                self.connect_chat(&ctx, id, cwd.clone());
            }
            None => {}
        }
        if fresh {
            if ui.available_height() >= 108.0 {
                ui.add_space(ui.available_height() - 108.0);
                welcome(ui);
            }
            return;
        }
        let chat = self
            .state
            .chat_groups()
            .flat_map(|project| &project.chats)
            .find(|chat| chat.id == id)
            .unwrap();
        let runtime = self.runtime.get(&id);
        self.transcript_layout.gap = Some(self.state.settings.paragraph_gap.clamp(4.0, 22.0));
        super::markdown::with_project_links(ui, &cwd, |ui| {
            transcript(
                ui,
                chat,
                runtime,
                &mut self.markdown,
                &mut self.transcript_layout,
            );
        });
        if let Some(index) = self.transcript_layout.edit.take() {
            self.apply(Command::EditBranch(id, index));
        }
    }

    fn start_screen(&mut self, ui: &mut Ui) {
        let group = self.state.chat_groups().find(|g| Some(g.id) == self.state.active_project)
            .or(self.state.standalone.as_ref());
        let agent = self.chat_template(group).agent.name;
        let scope = group.map(|g| self.state.group_name(g))
            .unwrap_or_else(|| tr("Без проекта", "No project").to_owned());
        let mut send = false;
        let mut open = false;
        ui.add_space(((ui.available_height() - 260.0) * 0.43).max(0.0));
        Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
            centered(ui, CHAT_WIDTH, 0, |ui| {
                welcome(ui);
                ui.add_space(18.0);
                composer_frame().show(ui, |ui| {
                    if self.dictation.active() {
                        self.dictation.show(ui, 96.0, None, &mut self.focus_input);
                        return;
                    }
                    self.dictation.show_error(ui);
                    let response = egui::ScrollArea::vertical().max_height(96.0).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut self.start_message)
                            .desired_width(f32::INFINITY)
                            .desired_rows(2)
                            .margin(Margin::symmetric(8, 8))
                            .frame(false)
                            .hint_text(RichText::new(tr("Напишите сообщение…", "Write a message…")).color(quiet_color()))
                            .return_key(Some(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))))
                    }).inner;
                    if std::mem::take(&mut self.focus_input) {
                        response.request_focus();
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                            state.cursor.set_char_range(Some(CCursorRange::one(
                                CCursor::new(self.start_message.chars().count()),
                            )));
                            state.store(ui.ctx(), response.id);
                        }
                    }
                    ui.horizontal(|ui| {
                        open = icon(ui, Icon::Open, tr("Открыть папку", "Open folder"), CONTROL_HEIGHT).clicked();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let ready = !self.start_message.trim().is_empty();
                            let clicked = self.dictation.submit_button(ui, !ready, ready, tr("Отправить", "Send"));
                            send = ready && (clicked || (response.has_focus() && submit_pressed(ui)));
                            if ui.available_width() >= 240.0 {
                                ui.add_sized([150.0, 28.0], egui::Label::new(semibold(&agent).size(13.0).color(quiet_color())).truncate().halign(Align::Max));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(RichText::new(scope).color(quiet_color())).truncate());
                            });
                        });
                    });
                });
                ui.add_space(8.0);
                if !self.dictation.active() && self.start_message.is_empty() && let Some(prompt) = starters(ui) {
                    self.fill_composer(prompt.to_owned());
                }
            });
        });
        if open {
            self.apply(Command::Open);
        } else if send {
            self.apply(self.new_chat_command());
            let cwd = self.state.chat_groups()
                .find(|g| Some(g.id) == self.state.active_project).map(|g| g.path.clone());
            if let (Some(id), Some(cwd)) = (self.state.selected, cwd) {
                self.submit(ui.ctx(), id, cwd);
            }
        }
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        selected: Option<(Uuid, Uuid, &str, &str, Option<Provider>)>,
    ) -> Option<Command> {
        let mut command = None;
        Frame::new()
            .inner_margin(Margin::symmetric(14, 9))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), CONTROL_HEIGHT),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if let Some((project, id, name, title, provider)) = selected {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.subagent_toggle(ui, id);
                                if icon(ui, Icon::Add, tr("Новый чат", "New chat"), CONTROL_HEIGHT).clicked()
                                {
                                    command = Some(Command::New(project));
                                }
                                let button = toolbar_style(ui, |ui| {
                                    ui.add(Button::new(tr("Контекст", "Context")).frame_when_inactive(false))
                                });
                                menu::show(&button, Placement::Below, 344.0, |menu| {
                                    if let Some(chat) = self
                                        .state
                                        .chat_groups()
                                        .flat_map(|project| &project.chats)
                                        .find(|chat| chat.id == id)
                                    {
                                        let runtime = self.runtime.get(&id);
                                        menu.inset(|ui| context_menu(ui, chat, runtime));
                                        menu.separator();
                                        let available = chat.can_compact()
                                            && runtime.is_none_or(|runtime| runtime.can_compact());
                                        if menu
                                            .add_enabled(
                                                available,
                                                menu::action(Icon::Compact, tr("Сжать контекст", "Compact context")),
                                            )
                                            .on_hover_text(tr(
                                                "Продолжить в новой сессии агента с кратким контекстом. Переписка останется в чате.",
                                                "Continue in a fresh agent session with a summary. Chat history stays here.",
                                            ))
                                            .on_disabled_hover_text(if chat.can_compact() {
                                                tr("Дождитесь завершения работы агента.", "Wait for the agent to finish.")
                                            } else {
                                                tr("Нет новых сообщений для сжатия.", "No new messages to compact.")
                                            })
                                            .clicked()
                                        {
                                            command = Some(Command::Compact(id));
                                        }
                                        let idle = runtime.is_none_or(|runtime| !runtime.busy());
                                        if menu
                                            .add_enabled(
                                                idle && chat.can_fork(),
                                                menu::action(Icon::Branches, tr(
                                                    "Новый чат с кратким контекстом",
                                                    "New chat with a summary",
                                                )),
                                            )
                                            .on_disabled_hover_text(if idle {
                                                tr("Сначала отправьте сообщение в чат.", "Send a message in this chat first.")
                                            } else {
                                                tr("Дождитесь завершения работы агента.", "Wait for the agent to finish.")
                                            })
                                            .clicked()
                                        {
                                            command = Some(Command::Fork(project, id));
                                        }
                                    }
                                });
                                subscription_quota(ui, provider, &mut self.quotas);
                                if ui.available_width() > 116.0
                                    && let Some((used, limit)) = self.runtime.get(&id).and_then(|r| r.context_usage)
                                    && limit > 0
                                {
                                    let fraction = (used as f32 / limit as f32).clamp(0.0, 1.0);
                                    let (rect, ring) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                    ui.painter().circle_stroke(rect.center(), 8.0, (2.5, line_color()));
                                    let points = (0..=40).map(|n| {
                                        let a = std::f32::consts::TAU * (fraction * n as f32 / 40.0 - 0.25);
                                        rect.center() + vec2(a.cos(), a.sin()) * 8.0
                                    }).collect();
                                    ui.painter().add(egui::Shape::line(points, Stroke::new(2.5_f32, if fraction > 0.9 { red_color() } else { mint() })));
                                    ring.on_hover_text(format!("{}: {:.0}% · {used} / {limit}", tr("Контекст", "Context"), fraction * 100.0));
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    if let Some(action) = self.chat_menu(ui, project, id, name, title) {
                                        command = Some(action);
                                    }
                                });
                            });
                        }
                    },
                );
            });
        command
    }

    fn chat_menu(&self, ui: &mut Ui, project: Uuid, id: Uuid, name: &str, title: &str) -> Option<Command> {
        let width = ui.available_width();
        if width < 24.0 {
            return None;
        }
        let (rect, response) = ui.allocate_exact_size(vec2(width.min(420.0), 42.0), Sense::click());
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title));
        if response.hovered() || response.has_focus() || popup_open(&response) {
            ui.painter().rect_filled(rect, 8, well_color());
        }
        let label = |text: RichText, y, size| {
            let galley = egui::WidgetText::from(text.size(size)).into_galley(
                ui, Some(egui::TextWrapMode::Truncate), (rect.width() - 34.0).max(1.0), egui::TextStyle::Body,
            );
            let right = rect.left() + 8.0 + galley.size().x;
            ui.painter().galley(rect.left_top() + vec2(8.0, y), galley, text_color());
            right
        };
        label(RichText::new(name).color(quiet_color()), 2.0, 11.5);
        let right = label(semibold(title).color(text_color()), 18.0, 15.0);
        popup_chevron(ui, &response, egui::pos2(right + 12.0, rect.top() + 28.0), quiet_color(), popup_open(&response));
        menu::show(&response, Placement::Below, 264.0, |menu| {
            let chat = self.state.chat_groups().flat_map(|g| &g.chats).find(|c| c.id == id)?;
            self.chat_actions(menu, project, chat, false)
        }).flatten()
    }

    fn composer(
        &mut self,
        ui: &mut Ui,
        id: Uuid,
        cwd: &Path,
        pane_height: f32,
    ) -> Option<ComposerAction> {
        let chat = self
            .state
            .standalone
            .iter_mut()
            .chain(&mut self.state.projects)
            .flat_map(|project| &mut project.chats)
            .find(|chat| chat.id == id)
            .unwrap();
        let draft = self
            .drafts
            .entry(id)
            .or_insert_with(|| Draft::restore(&chat.draft));
        let runtime = self.runtime.entry(id).or_default();
        let turbo_enabled = self.state.settings.turbo();
        let mut toggle_turbo = false;
        let mut submit = false;
        let mut connect = false;
        let mut queue_action = None;
        let mut changed = false;
        let mut attachments_changed = false;
        let mut pick_folders = None;
        let mut remove_unavailable = None;
        let mut paths = Vec::new();
        let mut input = None;
        ui.push_id(id, |ui| {
            if let Some(folder) = &runtime.workspace_trust {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{}\n{}",
                            tr("Cursor не доверяет папке:", "Cursor does not trust this folder:"),
                            folder.display(),
                        ))
                        .color(red_color()),
                    )
                    .wrap()
                    .selectable(true),
                );
                #[cfg(windows)]
                {
                    ui.label(tr(
                        "Если доверяете папке, подтвердите это в Cursor, затем нажмите «Подключить».",
                        "If you trust this folder, confirm in Cursor, then select Connect.",
                    ));
                    if ui
                        .button(tr("Открыть запрос доверия Cursor", "Open Cursor trust prompt"))
                        .clicked()
                    {
                        runtime.error = crate::process::open_cursor_trust_console(folder)
                            .err()
                            .map(|error| {
                                format!(
                                    "{}: {error}",
                                    tr("Не удалось открыть Cursor CLI", "Could not open Cursor CLI"),
                                )
                            });
                    }
                }
                #[cfg(not(windows))]
                ui.label(tr(
                    "Запустите cursor-agent в этой папке. Если доверяете папке, подтвердите это в Cursor, затем нажмите «Подключить».",
                    "Run cursor-agent in this folder. If you trust this folder, confirm in Cursor, then select Connect.",
                ));
            }
            if runtime.background_process {
                ui.add(
                    egui::Label::new(
                        RichText::new(tr("Фоновый процесс запущен", "Background process running"))
                            .small()
                            .color(quiet_color()),
                    )
                    .truncate(),
                );
            }
            if !runtime.queued_prompts.is_empty() {
                queue_action = message_queue(ui, runtime, pane_height);
            }
            let input_height = (pane_height * 0.33).clamp(60.0, 168.0);
            if self.dictation.active() {
                composer_frame().show(ui, |ui| {
                    self.dictation.show(ui, input_height, Some(runtime), &mut self.focus_input);
                });
                return;
            }
            let mut frame = composer_frame().begin(ui);
            {
                let ui = &mut frame.content_ui;
                self.dictation.show_error(ui);
                {
                    let editor = draft.editor.get_or_insert_with(|| InlineEditor::new(&draft.prompt));
                    let mut output = egui::ScrollArea::vertical()
                        .id_salt("draft")
                        .max_height(input_height)
                        .show(ui, |ui| editor.show(ui, std::mem::take(&mut self.focus_input)))
                        .inner;
                    let focused = output.response.has_focus();
                    let enter = focused && !self.desktop.palette && !self.desktop.find && submit_pressed(ui);
                    if output.response.changed() {
                        editor.sync(&mut draft.prompt);
                        attachments_changed = true;
                    }
                    if editor.attachment_menu(ui, &output) {
                        editor.sync(&mut draft.prompt);
                        attachments_changed = true;
                        draft.attachment_error = None;
                    }
                    if let Some(cursor) = output.state.cursor.char_range().filter(|range| range.is_empty())
                        && let Some((start, query)) = editor.mention(cursor.primary.index)
                        && let Some(path) = self.files.mentions(ui, query)
                    {
                        output.state.cursor.set_char_range(Some(CCursorRange::two(
                            CCursor::new(start), cursor.primary,
                        )));
                        paths.push(path);
                    }
                    input = Some(output);
                    if !draft.unavailable.is_empty() {
                        egui::ScrollArea::vertical()
                            .id_salt("attachments")
                            .max_height((pane_height * 0.16).clamp(28.0, 76.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for (index, (path, _)) in draft.unavailable.iter().enumerate() {
                                        ui.push_id(index, |ui| {
                                            ui.horizontal(|ui| {
                                                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                                                let label = format!("{name} · {}", tr("недоступен", "unavailable"));
                                                ui.add(egui::Label::new(RichText::new(&label).small().color(quiet_color())).truncate())
                                                    .on_hover_text(&label);
                                                if icon(ui, Icon::Close, &format!("{} {name}", tr("Убрать", "Remove")), 19.0).clicked() {
                                                    remove_unavailable = Some(index);
                                                }
                                            });
                                        });
                                    }
                                });
                            });
                    }
                    if let Some(error) = &draft.attachment_error {
                        ui.add(egui::Label::new(RichText::new(error).small().color(red_color())).truncate());
                    }
                    if let Some(query) = draft.prompt.text.strip_prefix('/')
                        .filter(|query| !query.contains(char::is_whitespace)
                            && draft.prompt.files.is_empty())
                    {
                        let matches: Vec<_> = runtime.commands.iter()
                            .filter(|command| command.name.starts_with(query))
                            .take(8).collect();
                        let mut chosen = None;
                        if !matches.is_empty() {
                            egui::ScrollArea::vertical().id_salt("slash-commands").max_height((pane_height * 0.16).clamp(28.0, 116.0)).show(ui, |ui| {
                                for command in matches {
                                    ui.horizontal(|ui| {
                                        if ui.selectable_label(false, RichText::new(format!("/{}", command.name)).monospace()).clicked() {
                                            chosen = Some(format!("/{} ", command.name));
                                        }
                                        ui.add(egui::Label::new(RichText::new(&command.description).color(quiet_color()).small()).truncate());
                                    });
                                }
                            });
                        }
                        if let Some(command) = chosen {
                            draft.prompt.text = command;
                            draft.editor = None;
                            self.focus_input = true;
                        }
                    }
                    if draft.prompt.is_empty() && draft.unavailable.is_empty()
                        && runtime.failed_prompt.is_some()
                        && ui.button(tr("Вернуть сообщение в черновик", "Restore message to draft")).clicked()
                        && let Some(prompt) = runtime.failed_prompt.take()
                    {
                        draft.prompt = prompt;
                        draft.editor = None;
                        attachments_changed = true;
                        self.focus_input = true;
                    }
                    let width = ui.available_width();
                    let stop_width = if runtime.prompt_in_flight() { PRIMARY_HEIGHT + 6.0 } else { 0.0 };
                    let session_width = width - 2.0 * CONTROL_HEIGHT - PRIMARY_HEIGHT - stop_width - 24.0;
                    let retry = runtime.connection.is_none() && runtime.connection_attempted;
                    let model_index = if retry {
                        None
                    } else {
                        runtime.options.iter().position(|option| {
                            option.category.as_deref() == Some("model") && !option.choices.is_empty()
                        })
                    };
                    let has_settings = !retry && runtime.options.len() > usize::from(model_index.is_some());
                    let split = session_width < if model_index.is_some() {
                        if has_settings { 216.0 } else { 174.0 }
                    } else {
                        146.0
                    };
                    let mut session_action = None;
                    if split {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            session_action = session_controls(ui, chat, runtime, &self.state.agents, width, model_index, has_settings, retry);
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let attach = icon(ui, Icon::AttachmentMenu, tr("Добавить вложение", "Add attachment"), CONTROL_HEIGHT);
                        menu::show(&attach, Placement::Above, 236.0, |menu| {
                            if menu.add(menu::action(Icon::Attach, tr("Прикрепить файлы…", "Attach files…"))).clicked() {
                                pick_folders = Some(false);
                            }
                            if menu.add(menu::action(Icon::Folder, tr("Прикрепить папки…", "Attach folders…"))).clicked() {
                                pick_folders = Some(true);
                            }
                        });
                        toggle_turbo = icon_toggle(
                            ui, Icon::Flame, tr("Турбо", "Turbo"), CONTROL_HEIGHT, turbo_enabled,
                        ).clicked();
                        if !split {
                            let controls_width = if model_index.is_some() {
                                314.0 + if has_settings { CONTROL_HEIGHT + 6.0 } else { 0.0 }
                            } else if retry {
                                260.0
                            } else if has_settings {
                                174.0
                            } else {
                                132.0
                            };
                            let controls_width = session_width.min(controls_width);
                            ui.add_space(session_width - controls_width);
                            session_action = session_controls(ui, chat, runtime, &self.state.agents, controls_width, model_index, has_settings, retry);
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let sending = runtime.prompt_in_flight();
                            let empty = draft.prompt.is_empty();
                            let enabled = !runtime.configuring && !empty
                                && draft.unavailable.is_empty();
                            let label = if sending || !runtime.queued_prompts.is_empty() {
                                tr("Добавить в очередь", "Add to queue")
                            } else {
                                tr("Отправить", "Send")
                            };
                            let clicked = self.dictation.submit_button(ui, empty && draft.unavailable.is_empty(), enabled, label);
                            submit = enabled && (clicked || enter);
                            runtime.stop_button(ui);
                        });
                    });
                    match session_action {
                        Some(SessionAction::Connect) => connect = true,
                        Some(SessionAction::Agent(agent)) => {
                            if runtime.select_agent(chat, agent) {
                                self.state.last_agent = Some(chat.agent.id.clone());
                                self.state.last_agent_config = Default::default();
                                changed = true;
                            }
                            self.focus_input = true;
                        }
                        None => {}
                    }
                }
            }
            let dragging = ui.input(|input| !input.raw.hovered_files.is_empty());
            if dragging {
                frame.frame.stroke = Stroke::new(1.0_f32, mint());
            } else if input.as_ref().is_some_and(|output| output.response.has_focus()) {
                frame.frame.stroke = Stroke::new(1.0_f32, line_color().lerp_to_gamma(mint(), 0.35));
            }
            frame.end(ui);
            ui.input(|input| {
                paths.extend(input.raw.dropped_files.iter().filter_map(|file| file.path.clone()));
            });
            if paste_requested(ui) && input.as_ref().is_some_and(|output| output.response.has_focus()) {
                match crate::attachment::clipboard_image() {
                    Ok(Some(path)) => paths.push(path),
                    Ok(None) => {}
                    Err(error) => {
                        draft.attachment_error = Some(format!("{} — {error}", tr("Не удалось вставить изображение", "Could not paste image")));
                        ui.ctx().request_repaint();
                    }
                }
            }
        });
        if let Some(index) = remove_unavailable {
            draft.unavailable.remove(index);
            attachments_changed = true;
        }
        if let Some(folders) = pick_folders {
            let dialog = rfd::FileDialog::new().set_directory(cwd);
            let selected = if folders {
                dialog.pick_folders()
            } else {
                dialog.pick_files()
            };
            paths.extend(selected.unwrap_or_default());
        }
        if !paths.is_empty() {
            draft.attachment_error = None;
            let mut files = Vec::new();
            for path in paths {
                match Attachment::open(&path) {
                    Ok(mut file)
                        if !draft
                            .prompt
                            .files
                            .iter()
                            .chain(&files)
                            .any(|existing| existing.same_file(&file)) =>
                    {
                        if let Some(index) = draft
                            .unavailable
                            .iter()
                            .position(|(path, _)| path == file.path())
                        {
                            file.mode = draft.unavailable.remove(index).1;
                        }
                        files.push(file);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        let name = path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy();
                        draft.attachment_error = Some(format!("{name} — {error}"));
                    }
                }
            }
            if !files.is_empty() {
                let editor = draft
                    .editor
                    .get_or_insert_with(|| InlineEditor::new(&draft.prompt));
                if let Err(error) = editor.insert_attachments(ui, input, files) {
                    draft.attachment_error = Some(error.to_owned());
                } else {
                    editor.sync(&mut draft.prompt);
                    attachments_changed = true;
                }
            }
            self.focus_input = true;
            ui.ctx().request_repaint();
        }
        if attachments_changed || chat.draft.text != draft.prompt.text {
            chat.draft = draft.record();
            changed = true;
        }
        if toggle_turbo {
            self.set_turbo(id, !turbo_enabled);
        } else if changed {
            self.changed();
        }
        if queue_action.is_some() {
            queue_action
        } else if submit {
            Some(ComposerAction::Send)
        } else if connect {
            Some(ComposerAction::Connect)
        } else {
            None
        }
    }
}

fn submit_pressed(ui: &Ui) -> bool {
    ui.input(|input| {
        input.events.iter().any(|event| matches!(event,
            egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. }
                if modifiers.is_none() || modifiers.matches_exact(Modifiers::COMMAND)
        ))
    })
}

impl Runtime {
    pub(super) fn stop_button(&mut self, ui: &mut Ui) {
        if self.prompt_in_flight()
            && primary_button(ui, Icon::Stop, !self.cancelling, tr("Остановить текущий запрос", "Stop current request")).clicked()
            && let Some(connection) = &self.connection
        {
            self.cancelling = connection.send(Action::Cancel);
        }
    }
}

fn starters(ui: &mut Ui) -> Option<&'static str> {
    let prompts = [
        (tr("Объяснить код", "Explain code"), tr("Объясни, как работает этот код:\n", "Explain how this code works:\n")),
        (tr("Найти ошибку", "Debug"), tr("Помоги найти причину ошибки:\n", "Help me diagnose this error:\n")),
        (tr("Составить план", "Make a plan"), tr("Составь пошаговый план для задачи: ", "Make a step-by-step plan for: ")),
    ];
    let mut choice = None;
    let width = 142.0;
    let gap = ui.spacing().item_spacing.x;
    let count = (((ui.available_width() + gap) / (width + gap)) as usize).min(prompts.len());
    if count > 0 {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() + gap - (width + gap) * count as f32) * 0.5);
            for (label, prompt) in prompts.into_iter().take(count) {
                let button = Button::new(RichText::new(label).size(13.0).color(text_color()))
                    .corner_radius(18)
                    .fill(base_color())
                    .stroke(Stroke::new(1.0_f32, line_color()));
                if ui.add_sized([width, CONTROL_HEIGHT], button).on_hover_text(prompt).clicked() {
                    choice = Some(prompt);
                }
            }
        });
    }
    choice
}

fn composer_frame() -> Frame {
    Frame::new()
        .fill(well_color())
        .stroke(Stroke::new(1.0_f32, line_color().lerp_to_gamma(quiet_color(), 0.16)))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(10, 8))
}

fn welcome(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        let (mark, _) = ui.allocate_exact_size(vec2(40.0, 34.0), Sense::hover());
        glyph(ui, Icon::Aero, mark.center(), 32.0, mint());
        let size = (ui.available_width() / 12.0).clamp(20.0, 34.0);
        ui.label(
            RichText::new(tr("С чего начнём?", "Where shall we start?"))
                .family(egui::FontFamily::Name("display".into()))
                .size(size)
                .color(text_color()),
        );
    });
}

fn message_queue(ui: &mut Ui, runtime: &mut Runtime, pane_height: f32) -> Option<ComposerAction> {
    enum Action {
        Edit(Uuid),
        FinishEdit(bool),
        Cancel(Uuid),
        Send(Uuid),
    }

    let mut action = None;
    let mut resume = false;
    let can_send_now = runtime.can_send_queued_now();
    let send_label = if runtime.running {
        tr(
            "Отправить сейчас и прервать текущий запрос",
            "Send now and interrupt the current request",
        )
    } else if runtime.prompt_in_flight() {
        tr("Отправить следующим", "Send next")
    } else {
        tr("Отправить сейчас", "Send now")
    };
    let editing_front = runtime.queue_edit.as_ref().is_some_and(|edit| {
        runtime
            .queued_prompts
            .front()
            .is_some_and(|(id, _)| *id == edit.id)
    });
    ui.horizontal_wrapped(|ui| {
        let count = runtime.queued_prompts.len();
        ui.label(semibold(format!("{}{count}", tr("В очереди: ", "Queued: "))).small());
        if runtime.can_start_prompt() && !editing_front {
            resume = ui
                .add(
                    Button::new(tr("Продолжить очередь", "Resume queue"))
                        .frame_when_inactive(false),
                )
                .clicked();
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("message-queue")
        .max_height((pane_height * 0.30).clamp(72.0, 156.0))
        .show(ui, |ui| {
            for (id, prompt) in &runtime.queued_prompts {
                ui.push_id(id, |ui| {
                    if let Some(edit) = runtime.queue_edit.as_mut().filter(|edit| edit.id == *id) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Редактирование сообщения", "Editing queued message"));
                            let can_save = !edit.editor.text.trim().is_empty();
                            if ui
                                .add_enabled(can_save, Button::new(tr("Сохранить", "Save")))
                                .clicked()
                            {
                                action = Some(Action::FinishEdit(true));
                            }
                            if ui.button(tr("Не сохранять", "Discard edits")).clicked() {
                                action = Some(Action::FinishEdit(false));
                            }
                        });
                        egui::ScrollArea::vertical()
                            .id_salt("queued-editor")
                            .max_height(64.0)
                            .show(ui, |ui| {
                                let output = edit.editor.show(ui, std::mem::take(&mut edit.focus));
                                edit.editor.attachment_menu(ui, &output);
                            });
                        return;
                    }

                    ui.horizontal(|ui| {
                        const ACTION_SIZE: f32 = 26.0;
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let preview = prompt
                            .text
                            .lines()
                            .find(|line| !line.trim().is_empty())
                            .map(str::trim)
                            .or_else(|| prompt.files.first()?.path().file_name()?.to_str())
                            .unwrap_or(tr("Вложение", "Attachment"));
                        let width = (ui.available_width()
                            - 3.0 * (ACTION_SIZE + ui.spacing().item_spacing.x))
                            .max(0.0);
                        ui.allocate_ui(vec2(width, ACTION_SIZE), |ui| {
                            ui.set_min_width(width);
                            ui.add(egui::Label::new(preview).truncate());
                        });
                        let edit = ui.add_enabled_ui(runtime.queue_edit.is_none(), |ui| {
                            icon(
                                ui,
                                Icon::Edit,
                                tr("Редактировать сообщение", "Edit message"),
                                ACTION_SIZE,
                            )
                        });
                        if edit.inner.clicked() {
                            action = Some(Action::Edit(*id));
                        }
                        if icon(
                            ui,
                            Icon::Close,
                            tr("Отменить отправку", "Cancel send"),
                            ACTION_SIZE,
                        )
                        .clicked()
                        {
                            action = Some(Action::Cancel(*id));
                        }
                        let send = ui.add_enabled_ui(can_send_now, |ui| {
                            icon(ui, Icon::Send, send_label, ACTION_SIZE)
                        });
                        if send.inner.clicked() {
                            action = Some(Action::Send(*id));
                        }
                    });
                });
            }
        });
    ui.add_space(4.0);
    match action {
        Some(Action::Edit(id)) => {
            if let Some((_, prompt)) = runtime.queued_prompts.iter().find(|(queued, _)| *queued == id)
            {
                runtime.queue_edit = Some(QueueEdit {
                    id,
                    editor: InlineEditor::new(prompt),
                    focus: true,
                    resume: false,
                });
            }
        }
        Some(Action::FinishEdit(save)) => {
            if let Some(edit) = runtime.queue_edit.take() {
                if save
                    && let Some((_, prompt)) = runtime
                        .queued_prompts
                        .iter_mut()
                        .find(|(id, _)| *id == edit.id)
                {
                    edit.editor.sync(prompt);
                    prompt.trim();
                }
                resume = edit.resume;
            }
        }
        Some(Action::Cancel(id)) => runtime.queued_prompts.retain(|(queued, _)| *queued != id),
        Some(Action::Send(id)) => return Some(ComposerAction::SendQueued(id)),
        None => {}
    }
    resume.then_some(ComposerAction::ResumeQueue)
}

fn subscription_quota(
    ui: &mut Ui,
    provider: Option<Provider>,
    quotas: &mut HashMap<Provider, AccountQuota>,
) {
    let quota = provider.map(|provider| {
        let quota = quotas.entry(provider).or_default();
        quota.update(provider, ui.ctx());
        quota
    });
    let balance = provider
        .zip(quota.as_deref())
        .and_then(|(provider, quota)| {
            let limits = quota.result.as_ref()?.as_ref().ok()?;
            provider.headline_limit(limits)
        })
        .map(|limit| limit.balance.text());
    let compact = ui.available_width() < 210.0;
    let label = match (compact, balance) {
        (true, Some(balance)) => balance,
        (_, Some(balance)) => format!("{}: {balance}", tr("Квота", "Quota")),
        (_, None) => tr("Квота: —", "Quota: —").into(),
    };
    let button = toolbar_style(ui, |ui| {
        ui.add(Button::new(label).frame_when_inactive(false).truncate())
    }).on_hover_text(tr("Квота подписки", "Subscription quota"));
    menu::show(&button, Placement::Below, 316.0, |menu| {
        let Some((provider, quota)) = provider.zip(quota) else {
            menu.inset(|ui| {
                ui.label(RichText::new(tr(
                    "Квота подписки недоступна для этого профиля.",
                    "Subscription quota is unavailable for this profile.",
                )).size(13.0).color(quiet_color()));
            });
            return;
        };
        menu.heading(&format!("{} · {}", provider.name(), tr("Остаток квоты", "Quota remaining")));
        menu.inset(|ui| {
            if let Some(Ok(limits)) = &quota.result {
                for limit in limits {
                    menu_stat(ui, &limit.label(), limit.balance.text());
                }
            }
            if quota.pending.is_some() {
                ui.label(RichText::new(tr("Обновляем данные…", "Refreshing…")).small().color(quiet_color()));
            } else if let Some(Err(error)) = &quota.result {
                ui.label(RichText::new(error).size(13.0).color(red_color()));
            }
        });
        menu.separator();
        if menu.add_enabled(quota.pending.is_none(), menu::action(Icon::Refresh, tr("Обновить", "Refresh"))).clicked() {
            quota.refresh(provider, menu.ui.ctx());
        }
        let link = menu.add(menu::action(Icon::ExternalLink, tr("Открыть у провайдера", "Open provider usage")))
            .on_hover_text(provider.usage_url());
        if link.clicked() || link.middle_clicked() {
            menu.ui.ctx().open_url(egui::OpenUrl {
                url: provider.usage_url().into(),
                new_tab: link.clicked_with_open_in_background(),
            });
            menu.ui.close();
        }
    });
}

fn menu_stat(ui: &mut Ui, name: &str, value: impl ToString) -> egui::Response {
    ui.horizontal(|ui| {
        let value = egui::WidgetText::from(RichText::new(value.to_string()).color(text_color()))
            .into_galley(ui, Some(egui::TextWrapMode::Wrap), ui.available_width() * 0.5, egui::TextStyle::Button);
        let width = (ui.available_width() - value.size().x - ui.spacing().item_spacing.x).max(1.0);
        let label = egui::WidgetText::from(RichText::new(name).size(13.0).color(quiet_color()))
            .into_galley(ui, Some(egui::TextWrapMode::Wrap), width, egui::TextStyle::Body);
        let response = ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(value));
        response
    }).inner
}

fn context_menu(ui: &mut Ui, chat: &Chat, runtime: Option<&Runtime>) {
    if let Some(runtime) = runtime {
        if let Some(tokens) = runtime.last_tokens {
            menu_stat(ui, tr("Последний запрос, токены", "Last turn tokens"), tokens);
        }
        if let Some(value) = &runtime.turn_cost {
            menu_stat(ui, tr("Стоимость запроса", "Turn cost"), value);
        }
        if let Some(value) = &runtime.session_cost {
            menu_stat(ui, tr("Стоимость сессии", "Session cost"), value);
        }
    }
    if let Some(usage) = &chat.reported_usage {
        menu_stat(
            ui,
            tr(
                "Расход токенов по данным агента",
                "Token usage reported by agent"
            ),
            usage.tokens
        )
        .on_hover_text(format!(
            "{}: {}",
            tr(
                "Учтены только ходы с отчётом агента",
                "Only turns with agent reports are included"
            ),
            usage.turns
        ));
    }
    if let Some((used, size)) = runtime.and_then(|runtime| runtime.context_usage) {
        menu_stat(ui, tr("Токены в контексте", "Context tokens"), format!("{used} / {size}"));
    } else if chat.reported_usage.is_none() {
        ui.label(RichText::new(tr(
            "Нет данных агента о токенах",
            "No token data from the agent",
        )).size(13.0).color(quiet_color()));
    }
    menu_stat(
        ui,
        tr("Текст, отправленный Aero", "Text sent by Aero"),
        format!("{:.1} {}", chat.sent_text_bytes as f64 / 1024.0, tr("КиБ", "KiB")),
    );
}

fn attachment_label(file: &Attachment) -> String {
    match file.mode {
        AttachmentMode::Auto => file.name.clone(),
        AttachmentMode::Link => format!("{} · {}", file.name, tr("ссылка", "link")),
        AttachmentMode::Lines { first, last } => format!("{} · {first}–{last}", file.name),
    }
}

fn attachment_options(trigger: &egui::Response, id: egui::Id, file: &mut Attachment) -> bool {
    let range_id = id.with("range");
    let mut mode = file.mode;
    menu::show(trigger, Placement::Context, 284.0, |menu| {
        menu.heading(&file.name);
        let auto = menu::action(Icon::File, tr("Автоматически", "Automatic"))
            .checked(mode == AttachmentMode::Auto);
        if menu.add(auto).on_hover_text(tr(
            "До 16 КиБ текста на сообщение, остальное — ссылками.",
            "Up to 16 KiB of attachment text per message; the rest is shared as links.",
        )).clicked() {
            mode = AttachmentMode::Auto;
        }
        let link = menu::action(Icon::Link, tr("Только ссылка", "Link only"))
            .checked(mode == AttachmentMode::Link);
        if menu.add(link).clicked() {
            mode = AttachmentMode::Link;
        }
        let count = file.line_count();
        if count == 0 {
            return;
        }
        menu.separator();
        let mut range = menu.ui.data(|data| data.get_temp(range_id)).unwrap_or_else(|| match mode {
            AttachmentMode::Lines { first, last } => (first, last),
            _ => (1, count.min(20)),
        });
        range.0 = range.0.clamp(1, count);
        range.1 = range.1.clamp(1, count);
        let (first, last) = menu.inset(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Строки", "Lines")).size(13.0).color(quiet_color()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().interact_size.x = 64.0;
                    let last = ui.add(egui::DragValue::new(&mut range.1).range(1..=count).speed(1))
                        .on_hover_text(tr("Последняя строка", "Last line"));
                    ui.label(tr("–", "–"));
                    let first = ui.add(egui::DragValue::new(&mut range.0).range(1..=count).speed(1))
                        .on_hover_text(tr("Первая строка", "First line"));
                    (first, last)
                }).inner
            }).inner
        });
        menu.track(&first);
        menu.track(&last);
        menu.ui.data_mut(|data| data.insert_temp(range_id, range));
        let lines = menu::action(Icon::Lines, tr("Выбрать строки", "Use line range"))
            .checked(matches!(mode, AttachmentMode::Lines { .. }));
        if menu.add_enabled(range.0 <= range.1, lines)
            .on_disabled_hover_text(tr(
                "Начальная строка не может быть больше конечной.",
                "The first line cannot be after the last line.",
            ))
            .clicked()
        {
            mode = AttachmentMode::Lines { first: range.0, last: range.1 };
        }
    });
    let changed = file.mode != mode;
    file.mode = mode;
    changed
}

const CHIP_WIDTH: f32 = 106.0;
const CHIP_HEIGHT: f32 = 23.0;

const TOKEN_START: u32 = 0xF0000;
const TOKEN_COUNT: usize = 0xFFFE;

fn token_index(c: char) -> Option<usize> {
    let index = (c as u32).wrapping_sub(TOKEN_START) as usize;
    (index < TOKEN_COUNT).then_some(index)
}

// Private editor tokens act as single characters so egui handles selection, deletion and undo.
pub(super) struct InlineEditor {
    id: egui::Id,
    text: String,
    files: Vec<Attachment>,
}

impl InlineEditor {
    fn mention(&self, caret: usize) -> Option<(usize, &str)> {
        let end = self.text.char_indices().nth(caret).map_or(self.text.len(), |(i, _)| i);
        let prefix = &self.text[..end];
        let word = prefix.rsplit(char::is_whitespace).next()?;
        let query = word.strip_prefix('@')?;
        if query.chars().any(|c| token_index(c).is_some()) { return None; }
        Some((caret.checked_sub(word.chars().count())?, query))
    }

    fn new(prompt: &Prompt) -> Self {
        let mut editor = Self {
            id: egui::Id::new(Uuid::new_v4()),
            text: String::new(),
            files: Vec::new(),
        };
        let mut start = 0;
        for (offset, file) in inline_files(&prompt.text, &prompt.files, |file| file.inline_at) {
            editor.text.push_str(&prompt.text[start..offset]);
            if let Some(token) = Self::token(editor.files.len()) {
                editor.text.push(token);
                editor.files.push(file.clone());
            }
            start = offset;
        }
        editor.text.push_str(&prompt.text[start..]);
        editor
    }

    fn token(index: usize) -> Option<char> {
        (index < TOKEN_COUNT).then(|| char::from_u32(TOKEN_START + index as u32).unwrap())
    }

    fn sync(&self, prompt: &mut Prompt) {
        prompt.text.clear();
        prompt.files.clear();
        for c in self.text.chars() {
            if let Some(index) = token_index(c) {
                if let Some(file) = self.files.get(index) {
                    let mut file = file.clone();
                    file.inline_at = Some(prompt.text.len());
                    prompt.files.push(file);
                }
            } else {
                prompt.text.push(c);
            }
        }
    }

    fn show(&mut self, ui: &mut Ui, focus: bool) -> TextEditOutput {
        if ui.memory(|mem| mem.has_focus(self.id)) {
            ui.input_mut(|input| {
                for event in &mut input.events {
                    if let egui::Event::Text(text)
                    | egui::Event::Paste(text)
                    | egui::Event::Ime(
                        egui::ImeEvent::Commit(text) | egui::ImeEvent::Preedit(text),
                    ) = event
                    {
                        text.retain(|c| token_index(c).is_none());
                    }
                }
            });
        }
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, width| {
            let mut job = LayoutJob::default();
            let mut start = 0;
            let text = text.as_str();
            for (offset, c) in text
                .char_indices()
                .filter(|&(_, c)| token_index(c).is_some())
            {
                append_text(ui, &mut job, &text[start..offset]);
                append_attachment(&mut job, width);
                start = offset + c.len_utf8();
            }
            append_text(ui, &mut job, &text[start..]);
            job.wrap.max_width = width;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let output = egui::TextEdit::multiline(&mut self.text)
            .id(self.id)
            .frame(false)
            .margin(Margin::symmetric(8, 8))
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .text_color(text_color())
            .hint_text(RichText::new(tr("Напишите сообщение…", "Write a message…")).color(quiet_color()))
            .return_key(Some(egui::KeyboardShortcut::new(
                Modifiers::SHIFT,
                Key::Enter,
            )))
            .layouter(&mut layouter)
            .show(ui);
        if focus {
            output.response.request_focus();
        }
        if output.response.has_focus() {
            ui.output_mut(|output| {
                for command in &mut output.commands {
                    if let egui::OutputCommand::CopyText(text) = command {
                        text.retain(|c| token_index(c).is_none());
                    }
                }
            });
        }
        let selection = output
            .cursor_range
            .map(|range| range.as_sorted_char_range());
        let painter = ui.painter_at(output.text_clip_rect);
        for (position, c) in self.text.chars().enumerate() {
            if let Some(file) = token_index(c).and_then(|index| self.files.get(index)) {
                let rect = attachment_rect(&output.galley, output.galley_pos, position);
                let label = attachment_label(file);
                paint_attachment(
                    ui,
                    &painter,
                    rect,
                    &label,
                    file.is_directory(),
                    selection
                        .as_ref()
                        .is_some_and(|range| range.contains(&position)),
                );
                let rect = rect.intersect(painter.clip_rect());
                if rect.is_positive() && ui.is_rect_visible(rect) {
                    ui.interact(rect, self.id.with(position), Sense::hover())
                        .on_hover_ui(|ui| {
                            attachment_preview(
                                ui,
                                &label,
                                file.preview.as_deref(),
                                file.preview_text().as_deref(),
                                file.is_directory(),
                            );
                            if !file.is_directory() {
                                ui.label(RichText::new(tr(
                                    "Правый клик — параметры отправки",
                                    "Right-click for send options",
                                )).small().color(quiet_color()));
                            }
                        });
                }
            }
        }
        output
    }

    fn attachment_menu(&mut self, ui: &Ui, output: &TextEditOutput) -> bool {
        let response = &output.response;
        let target_id = self.id.with("attachment-menu");
        let keyboard = menu::context_key(response);
        let target = if response.secondary_clicked() || keyboard {
            let pointer = response.interact_pointer_pos().filter(|p| output.text_clip_rect.contains(*p));
            let caret = output.cursor_range.map(|range| range.primary.index);
            let target = self.text.chars().enumerate().find_map(|(position, c)| {
                let index = token_index(c)?;
                let hit = if keyboard {
                    caret == Some(position) || caret == Some(position + 1)
                } else {
                    pointer.is_some_and(|p| attachment_rect(&output.galley, output.galley_pos, position).contains(p))
                };
                hit.then_some(index)
            });
            ui.data_mut(|data| data.insert_temp(target_id, target));
            target
        } else {
            ui.data(|data| data.get_temp::<Option<usize>>(target_id))
                .flatten()
        };
        let Some(file) = target.and_then(|index| self.files.get_mut(index)) else {
            return false;
        };
        if file.is_directory() {
            return false;
        }
        attachment_options(response, target_id.with(target), file)
    }

    fn insert_attachments(
        &mut self,
        ui: &Ui,
        output: Option<TextEditOutput>,
        files: Vec<Attachment>,
    ) -> Result<(), &'static str> {
        if self.files.len() + files.len() > TOKEN_COUNT {
            return Err(tr(
                "Слишком много вложений в черновике",
                "Too many attachments in this draft",
            ));
        }
        let mut output = output.filter(|output| output.response.id == self.id);
        let end = self.text.chars().count();
        let selection = output
            .as_ref()
            .and_then(|output| output.state.cursor.char_range())
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(end)));
        let range = selection.as_sorted_char_range();
        let mut inserted = String::new();
        let count = files.len();
        for file in files {
            inserted.push(Self::token(self.files.len()).unwrap());
            self.files.push(file);
        }
        let mut undoer = output.as_ref().map(|output| output.state.undoer());
        if let Some(undoer) = &mut undoer {
            undoer.add_undo(&(selection, self.text.clone()));
        }
        let mut offsets = self.text.char_indices().map(|(offset, _)| offset);
        let byte_start = offsets.nth(range.start).unwrap_or(self.text.len());
        let byte_end = if range.is_empty() {
            byte_start
        } else {
            offsets.nth(range.len() - 1).unwrap_or(self.text.len())
        };
        self.text.replace_range(byte_start..byte_end, &inserted);
        if let Some(output) = &mut output {
            let cursor = CCursorRange::one(CCursor::new(range.start.min(end) + count));
            output.state.cursor.set_char_range(Some(cursor));
            let mut undoer = undoer.unwrap();
            undoer.add_undo(&(cursor, self.text.clone()));
            output.state.set_undoer(undoer);
            output.state.clone().store(ui.ctx(), self.id);
        }
        Ok(())
    }
}

fn append_text(ui: &Ui, job: &mut LayoutJob, text: &str) {
    if !text.is_empty() {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                valign: Align::Center,
                ..egui::TextFormat::simple(egui::TextStyle::Body.resolve(ui.style()), text_color())
            },
        );
    }
}

fn append_attachment(job: &mut LayoutJob, width: f32) {
    job.append(
        "\u{2003}",
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional((CHIP_WIDTH + 6.0).min(width.max(1.0))),
            line_height: Some(CHIP_HEIGHT + 4.0),
            color: egui::Color32::TRANSPARENT,
            ..Default::default()
        },
    );
}

fn attachment_rect(galley: &egui::Galley, origin: egui::Pos2, position: usize) -> egui::Rect {
    let cursor = galley.layout_from_cursor(CCursor {
        index: position,
        prefer_next_row: true,
    });
    let row = &galley.rows[cursor.row];
    let left = row.x_offset(cursor.column);
    let right = row.x_offset(cursor.column + 1);
    egui::Rect::from_center_size(
        origin + row.pos.to_vec2() + vec2((left + right) * 0.5, row.height() * 0.5),
        vec2((right - left - 6.0).clamp(0.0, CHIP_WIDTH), CHIP_HEIGHT),
    )
}

fn paint_attachment(
    ui: &Ui,
    painter: &egui::Painter,
    rect: egui::Rect,
    name: &str,
    directory: bool,
    selected: bool,
) {
    if rect.width() < 24.0 || !painter.clip_rect().intersects(rect) {
        return;
    }
    let fill = if selected {
        base_color().lerp_to_gamma(mint(), 0.14)
    } else {
        base_color()
    };
    painter.rect_filled(rect, 5, fill);
    paint_glyph(
        painter,
        if directory { Icon::Folder } else { Icon::Attach },
        egui::pos2(rect.left() + 11.0, rect.center().y),
        13.0,
        quiet_color(),
    );
    let label = egui::WidgetText::from(RichText::new(name).small().color(text_color())).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 26.0).max(0.0),
        egui::TextStyle::Small,
    );
    painter
        .with_clip_rect(painter.clip_rect().intersect(rect))
        .galley(
            egui::pos2(rect.left() + 21.0, rect.center().y - label.size().y * 0.5),
            label,
            text_color(),
        );
    painter.rect_stroke(
        rect,
        5,
        Stroke::new(1.0_f32, if selected { mint() } else { line_color() }),
        egui::StrokeKind::Inside,
    );
}

fn attachment_preview(
    ui: &mut Ui,
    name: &str,
    image: Option<&str>,
    text: Option<&str>,
    directory: bool,
) {
    ui.set_max_width(280.0);
    ui.label(RichText::new(name).strong());
    if let Some(texture) = image.and_then(|image| preview_texture(ui.ctx(), image)) {
        let size = texture.size_vec2();
        let scale = (256.0 / size.x).min(192.0 / size.y);
        ui.image((texture.id(), size * scale));
    } else if let Some(text) = text {
        if text.is_empty() {
            ui.label(if directory {
                tr("Пустая папка", "Empty folder")
            } else {
                tr("Пустой файл", "Empty file")
            });
        } else {
            ui.label(RichText::new(text).monospace());
        }
    } else {
        ui.label(
            RichText::new(tr("Предпросмотр недоступен", "Preview unavailable"))
                .small()
                .color(quiet_color()),
        );
    }
}

fn preview_texture(ctx: &egui::Context, preview: &str) -> Option<egui::TextureHandle> {
    type Textures = egui::cache::FramePublisher<egui::Id, Option<egui::TextureHandle>>;
    let key = egui::Id::new(preview);
    let cached = ctx.memory_mut(|mem| mem.caches.cache::<Textures>().get(&key).cloned());
    let texture = cached.unwrap_or_else(|| {
        let rgba = crate::attachment::decode_preview(preview)?;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        Some(ctx.load_texture("attachment preview", image, egui::TextureOptions::LINEAR))
    });
    ctx.memory_mut(|mem| mem.caches.cache::<Textures>().set(key, texture.clone()));
    texture
}

/// True on the frame Ctrl+V is pressed while the clipboard holds no text.
/// egui-winit swallows Ctrl+V and reports nothing when the clipboard has only an image.
fn paste_requested(ui: &Ui) -> bool {
    let (focused, command, text_pasted, key_event) = ui.input(|input| {
        (
            input.focused,
            input.modifiers.command,
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Paste(_))),
            input.events.iter().any(|event| {
                matches!(event, egui::Event::Key { key: Key::V, pressed: true, modifiers, .. } if modifiers.command)
            }),
        )
    });
    #[cfg(windows)]
    let key_event = {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WAS_DOWN: AtomicBool = AtomicBool::new(false);
        // VK_V = 0x56; the high bit means the key is currently down.
        let down =
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x56) < 0 };
        let pressed = down && !WAS_DOWN.swap(true, Ordering::Relaxed);
        if !down {
            WAS_DOWN.store(false, Ordering::Relaxed);
        }
        key_event || pressed
    };
    focused && command && !text_pasted && key_event
}

fn toolbar_style<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(6.0, 4.0);
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
        ui.visuals_mut().widgets.open.bg_stroke = Stroke::NONE;
        add(ui)
    })
    .inner
}

enum SessionAction {
    Connect,
    Agent(model::Agent),
}

fn session_controls(
    ui: &mut Ui,
    chat: &Chat,
    runtime: &mut Runtime,
    agents: &[model::Agent],
    width: f32,
    model_index: Option<usize>,
    has_settings: bool,
    retry: bool,
) -> Option<SessionAction> {
    let gap = ui.spacing().item_spacing.x;
    let names_width = width - if has_settings { CONTROL_HEIGHT + gap } else { 0.0 };
    let retry_width = if width >= 260.0 { 112.0 } else { CONTROL_HEIGHT };
    let profile_width = if model_index.is_some() {
        (names_width * 0.42).clamp(64.0, 132.0)
    } else {
        132.0_f32.min(names_width - if retry { retry_width + gap } else { 0.0 })
    };
    if let Some(agent) = provider_picker(ui, chat, runtime, agents, profile_width) {
        return Some(SessionAction::Agent(agent));
    }
    if retry {
        let response = if retry_width > CONTROL_HEIGHT {
            toolbar_style(ui, |ui| {
                ui.add(Button::new(tr("Подключить", "Connect")).frame_when_inactive(false))
            })
        } else {
            icon(ui, Icon::Connect, tr("Подключить агента", "Connect agent"), CONTROL_HEIGHT)
        };
        return response.clicked().then_some(SessionAction::Connect);
    }
    let selection = ui
        .add_enabled_ui(!runtime.busy() && !runtime.configuring, |ui| {
            let model = model_index.and_then(|index| {
                let width = (names_width - profile_width - gap).min(176.0);
                model_search(ui, &runtime.options[index], width)
            });
            let settings = if has_settings {
                session_settings(ui, &runtime.options, model_index)
            } else {
                None
            };
            model.or(settings)
        })
        .inner;
    if let Some((id, value)) = selection
        && let Some(connection) = &runtime.connection
    {
        runtime.configuring = connection.send(Action::Config(id, value));
    }
    None
}

fn provider_picker(
    ui: &mut Ui,
    chat: &Chat,
    runtime: &Runtime,
    agents: &[model::Agent],
    width: f32,
) -> Option<model::Agent> {
    let provider = runtime.next_agent.as_ref().unwrap_or(&chat.agent);
    ui.add_enabled_ui(runtime.next_agent.is_none() && !runtime.configuring, |ui| {
        let trigger = picker_text(ui, &provider.name, width, None);
        menu::show(&trigger, Placement::Above, 238.0, |menu| {
            let presets = model::presets();
            for (index, agent) in presets.iter().chain(agents).enumerate() {
                if index == presets.len() {
                    menu.separator();
                }
                let selected = agent.id == chat.agent.id;
                if menu.add(menu::choice(selected, &agent.name)).clicked() && !selected {
                    return Some(agent.clone());
                }
            }
            None
        }).flatten()
    })
    .inner
}

const PICKER_HEIGHT: f32 = 28.0;

fn picker_text(ui: &mut Ui, name: &str, width: f32, open: Option<bool>) -> egui::Response {
    toolbar_style(ui, |ui| {
        ui.spacing_mut().interact_size.y = PICKER_HEIGHT;
        ui.allocate_ui(vec2(width, PICKER_HEIGHT), |ui| {
            ui.set_max_width(width);
            let button = Button::new(name)
                .frame_when_inactive(false)
                .min_size(vec2(0.0, PICKER_HEIGHT))
                .truncate();
            menu::picker(ui, button, open).on_hover_text(name)
        })
        .inner
    })
}

#[derive(Clone, Default)]
struct ModelSearch {
    query: String,
    cursor: Option<usize>,
    focus_pending: bool,
}

fn model_search(ui: &mut Ui, model: &acp::Config, width: f32) -> Option<(String, serde_json::Value)> {
    let id = ui.make_persistent_id(("model-search", &model.id));
    let field_id = id.with("field");
    let state: Option<ModelSearch> = ui.data_mut(|data| data.remove_temp(id))
        .filter(|_| egui::Popup::is_id_open(ui.ctx(), id));
    let name = model.current_name();
    let name = if name.is_empty() {
        tr("Модель", "Model")
    } else {
        name
    };
    let trigger = picker_text(ui, name, width, Some(state.is_some()));
    let opening = trigger.clicked() && state.is_none();
    let (escape, tab) = ui.input(|input| (input.key_pressed(Key::Escape), input.key_pressed(Key::Tab)));
    if !ui.is_enabled() || (!opening && (state.is_none() || trigger.clicked() || escape || tab)) {
        if state.is_some() {
            egui::Popup::close_id(ui.ctx(), id);
            ui.memory_mut(|mem| mem.surrender_focus(field_id));
            if escape && ui.is_enabled() {
                trigger.request_focus();
            }
        }
        return None;
    }
    let mut state = state.unwrap_or_else(|| ModelSearch {
        focus_pending: true,
        ..Default::default()
    });
    let popup = menu::surface(
        egui::Popup::from_toggle_button_response(&trigger)
            .id(id)
            .align(egui::RectAlign::TOP_START)
            .gap(6.0),
        304.0,
        |ui| {
            if state.focus_pending && !opening && ui.is_enabled() {
                ui.memory_mut(|mem| mem.request_focus(field_id));
                state.focus_pending = false;
            }
            let field = ui.add(
                text_field(&mut state.query)
                    .id(field_id)
                    .font(egui::TextStyle::Button)
                    .margin(Margin::symmetric(8, 4))
                    .min_size(vec2(0.0, PICKER_HEIGHT))
                    .desired_width(ui.available_width())
                    .hint_text(tr("Поиск модели…", "Search models…"))
                    .return_key(None),
            );
            // The first popup pass can be invisible; a trigger click can also clear focus during layout.
            if state.focus_pending && field.enabled() {
                field.request_focus();
                state.focus_pending = false;
            }
            let query = state.query.to_lowercase();
            let matches: Vec<_> = model
                .choices
                .iter()
                .filter(|(key, name)| {
                    let name = name.to_lowercase();
                    let key = key.to_lowercase();
                    query
                        .split_whitespace()
                        .all(|word| name.contains(word) || key.contains(word))
                })
                .collect();
            let reset_scroll = opening || field.changed();
            if reset_scroll {
                state.cursor = None;
            }
            let (down, up, enter) = if field.has_focus() && !opening {
                ui.input_mut(|input| {
                    (
                        input.consume_key(Modifiers::NONE, Key::ArrowDown),
                        input.consume_key(Modifiers::NONE, Key::ArrowUp),
                        input.consume_key(Modifiers::NONE, Key::Enter),
                    )
                })
            } else {
                (false, false, false)
            };
            if !matches.is_empty() {
                if down {
                    state.cursor = Some(state.cursor.map_or(0, |row| (row + 1).min(matches.len() - 1)));
                } else if up {
                    state.cursor = Some(state.cursor.map_or(matches.len() - 1, |row| row.saturating_sub(1)));
                }
            }
            let mut selected = enter
                .then(|| matches.get(state.cursor.unwrap_or(0)))
                .flatten()
                .map(|choice| &choice.0);
            // The popup opens upwards: keep the search field still as results narrow.
            ui.add_space(4.0);
            let gap = ui.spacing().item_spacing.y;
            let height = ((menu::ROW_HEIGHT + gap) * model.choices.len() as f32 - gap)
                .min(ui.available_height()).max(menu::ROW_HEIGHT);
            let mut list = egui::ScrollArea::vertical()
                .min_scrolled_height(menu::ROW_HEIGHT)
                .max_height(height)
                .auto_shrink([false, false]);
            if reset_scroll {
                list = list.vertical_scroll_offset(0.0);
            }
            list.show(ui, |ui| {
                if matches.is_empty() {
                    let message = RichText::new(tr("Модели не найдены", "No matching models"))
                        .size(13.0).color(quiet_color());
                    ui.add_sized(vec2(ui.available_width(), height), egui::Label::new(message));
                }
                for (row, &(key, name)) in matches.iter().enumerate() {
                    let highlighted = state.cursor == Some(row);
                    let response = ui.push_id(key, |ui| {
                        menu::choice(model.current.as_str() == Some(key), name).draw(ui, Some(highlighted))
                    }).inner;
                    if highlighted && (up || down) {
                        response.scroll_to_me(Some(Align::Center));
                    }
                    if response.clicked() {
                        selected = Some(key);
                    }
                }
            });
            selected
        },
    );
    if let Some(popup) = popup {
        if let Some(key) = popup.inner {
            egui::Popup::close_id(ui.ctx(), id);
            trigger.request_focus();
            return (model.current.as_str() != Some(key)).then(|| (model.id.clone(), key.clone().into()));
        }
        if opening || !popup.response.should_close() {
            ui.data_mut(|data| data.insert_temp(id, state));
        } else {
            ui.memory_mut(|mem| mem.surrender_focus(field_id));
        }
    }
    None
}

fn session_settings(
    ui: &mut Ui,
    options: &[acp::Config],
    model_index: Option<usize>,
) -> Option<(String, serde_json::Value)> {
    let label = tr("Параметры сессии", "Session settings");
    let trigger = icon(ui, Icon::Settings, label, CONTROL_HEIGHT);
    let mut selection = None;
    menu::show(&trigger, Placement::Above, 304.0, |menu| {
        let mut first = true;
        for (index, option) in options.iter().enumerate() {
            if Some(index) == model_index {
                continue;
            }
            if !first {
                menu.separator();
            }
            first = false;
            if let Some(enabled) = option.current.as_bool() {
                if menu.add(menu::toggle(enabled, &option.name)).clicked() {
                    selection = Some((option.id.clone(), (!enabled).into()));
                }
            } else {
                menu.heading(&option.name);
                for (key, name) in &option.choices {
                    let selected = option.current.as_str() == Some(key);
                    if menu.add(menu::choice(selected, name)).clicked() && !selected {
                        selection = Some((option.id.clone(), key.clone().into()));
                    }
                }
            }
        }
    });
    selection
}

fn centered(ui: &mut Ui, max_width: f32, left_gutter: i8, add: impl FnOnce(&mut Ui)) {
    let available = ui.available_rect_before_wrap();
    let visible = (ui.clip_rect().right() - available.left()).max(0.0);
    let available_width = available.width().min(visible);
    let width = available_width.min(max_width);
    let left = available.left() + (available_width - width) * 0.5;
    let max_rect = egui::Rect::from_min_max(
        egui::pos2(left, available.top()),
        egui::pos2(left + width, available.bottom()),
    );
    let mut column = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("column")
            .max_rect(max_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    let mut clip_rect = egui::Rect::from_x_y_ranges(max_rect.x_range(), ui.clip_rect().y_range());
    clip_rect.min.x -= f32::from(left_gutter);
    column.set_clip_rect(ui.clip_rect().intersect(clip_rect));
    column.set_width(width);
    add(&mut column);
    ui.allocate_exact_size(vec2(available_width, column.min_size().y), Sense::hover());
}

enum TranscriptJump {
    Prompt(usize),
    End,
}

fn transcript(
    ui: &mut Ui,
    chat: &Chat,
    runtime: Option<&Runtime>,
    cache: &mut CommonMarkCache,
    layout: &mut TranscriptLayout,
) {
    let prompts: Vec<_> = chat
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match item {
            Item::Text {
                role: Role::User,
                text,
                files,
            } => Some((index, text.as_str(), files.as_slice())),
            _ => None,
        })
        .collect();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let jump = if prompts.is_empty() {
            None
        } else {
            ui.allocate_ui_with_layout(
                vec2(PROMPT_RAIL_WIDTH, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| prompt_rail(ui, chat.id, &prompts, layout.current_prompt),
            )
            .inner
        };
        let jump = jump.or_else(|| layout.jump.take().filter(|(id, _)| *id == chat.id)
            .map(|(_, index)| TranscriptJump::Prompt(index)));
        ui.vertical(|ui| {
            let mut current_prompt = None;
            let scroll = egui::ScrollArea::vertical()
                .id_salt(("conversation", chat.id))
                .auto_shrink([false, false])
                .stick_to_bottom(jump.is_none())
                .animated(jump.is_none())
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin {
                            left: TOOL_DISCLOSURE_GUTTER,
                            right: 20,
                            top: TRANSCRIPT_MARGIN_Y,
                            bottom: TRANSCRIPT_MARGIN_Y,
                        })
                        .show(ui, |ui| {
                            centered(ui, CHAT_WIDTH, TOOL_DISCLOSURE_GUTTER, |ui| {
                                if !chat.handoff.is_empty() {
                                    egui::CollapsingHeader::new(tr(
                                        "Контекст из предыдущего чата",
                                        "Context from previous chat",
                                    ))
                                    .id_salt(chat.id)
                                    .icon(disclosure_chevron)
                                    .show(ui, |ui| {
                                        ui.label(&chat.handoff);
                                    });
                                    ui.add_space(12.0);
                                }
                                let prompt = match jump {
                                    Some(TranscriptJump::Prompt(index)) => Some(index),
                                    _ => None,
                                };
                                current_prompt = messages(ui, chat, runtime, cache, layout, prompt);
                            });
                        });
                    if matches!(jump, Some(TranscriptJump::End)) {
                        ui.scroll_to_cursor(Some(Align::Max));
                    }
                });
            let max_offset = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
            if scroll.state.offset.y >= max_offset {
                current_prompt = prompts.last().map(|&(index, _, _)| index);
            }
            let current_prompt = current_prompt.map(|index| (chat.id, index));
            if layout.current_prompt != current_prompt {
                layout.current_prompt = current_prompt;
                ui.ctx().request_repaint();
            }
        });
    });
}

fn prompt_rail(
    ui: &mut Ui,
    chat: Uuid,
    prompts: &[(usize, &str, &[model::MessageFile])],
    current: Option<(Uuid, usize)>,
) -> Option<TranscriptJump> {
    ui.set_width(PROMPT_RAIL_WIDTH);
    ui.add_space(f32::from(TRANSCRIPT_MARGIN_Y));
    egui::ScrollArea::vertical()
        .id_salt(("prompt-rail", chat))
        .auto_shrink([false, true])
        .show_rows(ui, 22.0, prompts.len() + 1, |ui, rows| {
            let mut jump = None;
            for row in rows {
                if row == prompts.len() {
                    if icon(
                        ui,
                        Icon::Down,
                        tr("В конец чата", "Go to end of chat"),
                        22.0,
                    )
                    .clicked()
                    {
                        jump = Some(TranscriptJump::End);
                    }
                    continue;
                }
                let (index, text, files) = prompts[row];
                let mut lines = text.trim().lines();
                let mut chars = lines.next().unwrap_or_default().trim_end().chars();
                let mut preview: String = chars.by_ref().take(100).collect();
                if chars.next().is_some() || lines.next().is_some() {
                    preview.push('…');
                }
                let preview = if preview.is_empty() {
                    files.first().map_or_else(
                        || tr("Сообщение без текста", "Message without text"),
                        model::MessageFile::name,
                    )
                } else {
                    &preview
                };
                let label = format!(
                    "{} {}: {preview}",
                    tr("К сообщению", "Go to message"),
                    row + 1,
                );
                let selected = current == Some((chat, index));
                let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        selected,
                        &label,
                    )
                });
                let lit = response.hovered() || response.has_focus();
                if lit {
                    ui.painter().rect_filled(rect, 6, active());
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        6,
                        Stroke::new(1.0_f32, mint()),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter().circle_filled(
                    rect.center(),
                    if selected { 4.0 } else { 3.0 },
                    if selected {
                        mint()
                    } else if lit {
                        text_color()
                    } else {
                        quiet_color()
                    },
                );
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(label)
                    .clicked()
                {
                    jump = Some(TranscriptJump::Prompt(index));
                }
            }
            jump
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn render_context() -> egui::Context {
        let ctx = egui::Context::default();
        fonts(&ctx);
        ctx
    }

    #[test]
    fn inline_attachments_follow_the_caret_and_survive_undo_and_draft_restore() {
        let directory = tempfile::tempdir().unwrap();
        let image = directory.path().join("reference.png");
        image::RgbaImage::new(12, 8).save(&image).unwrap();
        let note = directory.path().join("notes.txt");
        std::fs::write(&note, "notes").unwrap();
        let mut draft = Draft::default();
        draft.prompt.text = "ДоПосле".to_owned();
        let mut editor = InlineEditor::new(&draft.prompt);
        let context = render_context();
        let mut render =
            |events, check: &mut dyn FnMut(&mut Ui, &mut InlineEditor, TextEditOutput)| {
                let _ = context.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.set_width(120.0);
                            let output = editor.show(ui, true);
                            check(ui, &mut editor, output);
                        });
                    },
                );
            };
        render(vec![], &mut |ui, editor, mut output| {
            output
                .state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(2))));
            editor
                .insert_attachments(
                    ui,
                    Some(output),
                    [&image, &note, directory.path()]
                        .into_iter()
                        .map(|path| Attachment::open(path).unwrap())
                        .collect(),
                )
                .unwrap();
        });
        render(vec![], &mut |_, editor, output| {
            editor.sync(&mut draft.prompt);
            assert_eq!(output.state.cursor.char_range().unwrap().primary.index, 5);
            for position in 2..5 {
                let rect = attachment_rect(&output.galley, output.galley_pos, position);
                assert!(rect.width() >= 48.0 && output.text_clip_rect.contains_rect(rect));
            }
            assert!(draft.prompt.files.iter().all(|file| file.inline_at == Some("До".len())));
        });
        let saved = serde_json::to_string(&draft.record()).unwrap();
        let restored = Draft::restore(&serde_json::from_str(&saved).unwrap());
        assert_eq!(restored.prompt.files.len(), 3);
        assert!(restored.prompt.files.iter().all(|file| file.inline_at == Some("До".len())));

        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        render(
            vec![key(Key::Backspace, Modifiers::NONE)],
            &mut |_, editor, _| {
                editor.sync(&mut draft.prompt);
                assert_eq!(draft.prompt.files.len(), 2);
            },
        );
        render(
            vec![key(Key::Z, Modifiers::COMMAND)],
            &mut |_, editor, _| {
                editor.sync(&mut draft.prompt);
                assert_eq!(draft.prompt.text, "ДоПосле");
                assert_eq!(draft.prompt.files.len(), 3);
                assert!(draft.prompt.files[2].is_directory());
            },
        );
    }

    #[test]
    fn attachment_menu_keyboard_choice_does_not_submit_the_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "one\ntwo").unwrap();
        let mut editor = InlineEditor::new(&Prompt {
            files: vec![Attachment::open(&path).unwrap()],
            ..Default::default()
        });
        let id = editor.id;
        let ctx = render_context();
        let mut render = |key: Option<Key>| {
            let modifiers = if key == Some(Key::F10) { Modifiers::SHIFT } else { Modifiers::NONE };
            let events = key.into_iter().map(|key| egui::Event::Key {
                key, physical_key: None, pressed: true, repeat: false, modifiers,
            }).collect();
            let _ = ctx.run(
                egui::RawInput { events, modifiers, focused: true, ..Default::default() },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let output = editor.show(ui, key.is_none());
                        assert!(!output.response.has_focus() || !submit_pressed(ui));
                        editor.attachment_menu(ui, &output);
                    });
                },
            );
            editor.files[0].mode
        };
        render(None);
        render(Some(Key::F10));
        assert!(egui::Popup::is_any_open(&ctx));
        render(Some(Key::ArrowDown));
        assert!(render(Some(Key::Escape)) == AttachmentMode::Auto);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(ctx.memory(|m| m.has_focus(id)));
        render(Some(Key::F10));
        render(Some(Key::ArrowDown));
        assert!(render(Some(Key::Enter)) == AttachmentMode::Link);
        assert!(!egui::Popup::is_any_open(&ctx));

        render(Some(Key::F10));
        render(Some(Key::Tab));
        render(Some(Key::ArrowUp));
        render(Some(Key::Tab));
        render(Some(Key::Tab));
        assert!(matches!(render(Some(Key::Enter)), AttachmentMode::Lines { first: 2, last: 2 }));
    }

    #[test]
    fn image_preview_is_only_painted_on_hover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        image::RgbaImage::new(12, 8).save(&path).unwrap();
        let mut editor = InlineEditor::new(&Prompt {
            files: vec![Attachment::open(&path).unwrap()],
            ..Default::default()
        });
        let context = render_context();
        context.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let mut render = |events, time| {
            let mut center = egui::Pos2::ZERO;
            let output = context.run(
                egui::RawInput {
                    events,
                    time: Some(time),
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 480.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let output = editor.show(ui, false);
                        center = attachment_rect(&output.galley, output.galley_pos, 0).center();
                    });
                },
            );
            let preview = context.tessellate(output.shapes, output.pixels_per_point).iter().any(|shape| {
                matches!(&shape.primitive, egui::epaint::Primitive::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())
            });
            (center, preview)
        };
        let (center, preview) = render(vec![], 0.0);
        assert!(!preview);
        render(vec![egui::Event::PointerMoved(center)], 0.1);
        render(vec![], 0.4);
        assert!(render(vec![], 0.8).1);
        assert!(!render(vec![egui::Event::PointerGone], 1.0).1);
    }

    #[test]
    fn compact_composer_fits_and_keeps_keyboard_submission() {
        let context = egui::Context::default();
        let cwd = Path::new(".");
        let chat = Chat::new(model::presets()[1].clone());
        let id = chat.id;
        let mut app = Aero::with_state(
            &context,
            model::State {
                projects: vec![model::Project {
                    id: Uuid::new_v4(),
                    path: cwd.into(),
                    collapsed: false,
                    last_chat: Some(id),
                    chats: vec![chat],
                }],
                ..Default::default()
            },
            None,
            None,
        );
        app.focus_input = true;
        app.runtime.entry(id).or_default().options = vec![
            acp::Config {
                id: "model".into(),
                name: "Model".into(),
                current: "long".into(),
                choices: vec![("long".into(), "Long model display name ".repeat(4))],
                category: Some("model".into()),
            },
            acp::Config {
                id: "effort".into(),
                name: "Reasoning effort".into(),
                current: "high".into(),
                choices: vec![("high".into(), "High".into())],
                category: None,
            },
        ];
        let mut render = |events, running| {
            app.runtime.entry(id).or_default().running = running;
            let mut action = None;
            let _ = context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(310.0, 480.0),
                    )),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let right = ui.max_rect().right();
                        action = app.composer(ui, id, cwd, 480.0);
                        assert!(ui.min_rect().right() <= right + 1.0);
                    });
                },
            );
            action
        };
        assert!(render(vec![], false).is_none());
        let enter = |pressed| egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(render(vec![enter(true)], false).is_none());
        assert!(
            render(
                vec![enter(false), egui::Event::Text("Draft".to_owned())],
                false
            )
            .is_none()
        );
        assert!(matches!(
            render(vec![enter(true)], false),
            Some(ComposerAction::Send)
        ));
        assert!(render(vec![enter(false)], true).is_none());
        assert!(matches!(
            render(vec![enter(true)], true),
            Some(ComposerAction::Send)
        ));
    }

    #[test]
    fn queued_messages_are_visible_and_editable_without_opening_a_menu() {
        let context = egui::Context::default();
        fonts(&context);
        theme(&context);
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "attachment").unwrap();
        let mut runtime = Runtime::default();
        runtime.queued_prompts.extend([
            (first, Prompt {
                text: "First queued message".into(),
                files: vec![Attachment::open(&path).unwrap()],
            }),
            (second, Prompt {
                text: "Second queued message".into(),
                ..Default::default()
            }),
        ]);
        let render = |runtime: &mut Runtime, events| {
            let mut action = None;
            let mut right = 0.0;
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(310.0, 480.0))),
                    focused: true,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        right = ui.max_rect().right();
                        action = message_queue(ui, runtime, 480.0);
                        assert!(ui.min_rect().right() <= right + 1.0);
                    });
                },
            );
            (output, right, action)
        };
        let position = |output: &egui::FullOutput, text| {
            output.shapes.iter().find_map(|shape| {
                text_position(&shape.shape, text).filter(|pos| shape.clip_rect.contains(*pos))
            }).unwrap_or_else(|| panic!("{text} is not visible"))
        };
        let click = |runtime: &mut Runtime, pos| {
            render(runtime, vec![egui::Event::PointerMoved(pos)]);
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            render(runtime, vec![pointer(true)]);
            render(runtime, vec![pointer(false)]).2
        };

        let (output, right, _) = render(&mut runtime, vec![]);
        let first_y = position(&output, "First queued message").y;
        position(&output, "Second queued message");
        let edit = egui::pos2(right - 71.0, first_y);
        assert_eq!(
            render(&mut runtime, vec![egui::Event::PointerMoved(edit)]).0.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        click(&mut runtime, edit);
        assert_eq!(runtime.queue_edit.as_ref().unwrap().id(), first);
        render(&mut runtime, vec![]);
        let editor_id = runtime.queue_edit.as_ref().unwrap().editor.id;
        let mut state = egui::TextEdit::load_state(&context, editor_id).unwrap();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new("First queued message".len()),
        )));
        state.store(&context, editor_id);
        render(&mut runtime, vec![egui::Event::Text("Edited message".into())]);
        assert_eq!(runtime.queued_prompts[0].1.text, "First queued message");

        let (output, _, _) = render(&mut runtime, vec![]);
        click(&mut runtime, position(&output, tr("Сохранить", "Save")));
        assert_eq!(runtime.queued_prompts[0].1.text, "Edited message");
        assert_eq!(
            runtime.queued_prompts[0].1.files[0].path(),
            dunce::canonicalize(path).unwrap()
        );

        let (output, _, _) = render(&mut runtime, vec![]);
        let second_y = position(&output, "Second queued message").y;
        assert!(matches!(
            click(&mut runtime, egui::pos2(right - 13.0, second_y)),
            Some(ComposerAction::SendQueued(id)) if id == second
        ));
        click(&mut runtime, egui::pos2(right - 42.0, second_y));
        assert_eq!(runtime.queued_prompts.len(), 1);
        assert_eq!(runtime.queued_prompts[0].0, first);
    }

    #[test]
    fn header_shows_subscription_quota_instead_of_context_tokens() {
        let context = egui::Context::default();
        let mut app = Aero::with_state(&context, model::State::default(), None, None);
        let (project, id) = (Uuid::new_v4(), Uuid::new_v4());
        app.runtime.entry(id).or_default().context_usage = Some((2100, 128000));
        app.quotas.insert(
            Provider::Codex,
            AccountQuota {
                pending: None,
                result: Some(Ok(vec![crate::quota::Limit {
                    bucket: None,
                    window: crate::quota::Window::Minutes(300),
                    balance: crate::quota::Balance::Percent(68.0),
                }])),
                refresh_at: Some(std::time::Instant::now() + std::time::Duration::from_secs(60)),
            },
        );
        app.quotas.insert(
            Provider::Copilot,
            AccountQuota {
                result: Some(Ok(crate::quota::copilot(&serde_json::json!({
                    "quotaSnapshots": {
                        "chat": {"isUnlimitedEntitlement": true},
                        "completions": {"isUnlimitedEntitlement": true}
                    }
                })))),
                refresh_at: Some(std::time::Instant::now() + std::time::Duration::from_secs(60)),
                ..Default::default()
            },
        );
        for width in [330.0, 410.0, 800.0] {
            for provider in [None, Some(Provider::Copilot), Some(Provider::Codex)] {
                let output = context.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 480.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let right = ui.max_rect().right();
                            app.header(
                                ui,
                                Some((project, id, &"Project".repeat(12), &"Title".repeat(20), provider)),
                            );
                            assert!(ui.min_rect().right() <= right + 1.0);
                        });
                    },
                );
                let position = |labels: &[&str]| {
                    output
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) if labels.contains(&text.galley.text()) => {
                                Some(text.galley.rect.translate(text.pos.to_vec2()))
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let button = position(&["Контекст", "Context"]);
                let limit = match provider {
                    Some(Provider::Codex) if width == 330.0 => position(&["68%"]),
                    Some(Provider::Codex) => position(&["Квота: 68%", "Quota: 68%"]),
                    _ => position(&["Квота: —", "Quota: —"]),
                };
                assert!(
                    limit.right() < button.left()
                        && (limit.center().y - button.center().y).abs() <= 3.0,
                    "width {width}: limit at {limit:?}, context button at {button:?}"
                );
            }
        }
    }

    #[test]
    fn completed_tools_collapse_without_hiding_failures_or_pending_actions() {
        let mut chat = Chat::new(model::presets()[0].clone());
        for status in ["completed", "completed", "completed", "failed", "pending"] {
            chat.items_mut().push(Item::Tool(Arc::new(model::Tool {
                title: status.into(),
                status: status.into(),
                ..Default::default()
            })));
        }
        let ctx = render_context();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                messages(ui, &chat, None, &mut CommonMarkCache::default(), &mut TranscriptLayout::default(), None);
            });
        });
        let visible = |text| output.shapes.iter().any(|s| text_position(&s.shape, text).is_some());
        assert!(!visible("completed"));
        assert!(visible("failed") && visible("pending"));
        assert!(visible("Выполнено действий: 3") || visible("Completed actions: 3"));
    }

    #[test]
    fn thoughts_take_no_space_in_the_transcript() {
        let render = |include_thoughts| {
            let mut chat = Chat::new(model::presets()[1].clone());
            chat.append(Role::User, "Question");
            if include_thoughts {
                chat.append(Role::Thought, "Thinking before the answer");
            }
            chat.append(Role::Agent, "Answer");
            chat.append(Role::User, "Follow-up question");
            if include_thoughts {
                chat.append(Role::Thought, "Still thinking");
            }

            let context = render_context();
            let mut height = 0.0;
            let _ = context.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut cache = CommonMarkCache::default();
                    let mut layout = TranscriptLayout::default();
                    height = ui
                        .scope(|ui| messages(ui, &chat, None, &mut cache, &mut layout, None))
                        .response
                        .rect
                        .height();
                });
            });
            height
        };
        assert_eq!(render(true), render(false));
    }

    #[test]
    fn markdown_tables_wrap_and_keep_wide_columns_inside_the_transcript() {
        let context = egui::Context::default();
        fonts(&context);
        theme(&context);
        let description = "A description that needs to wrap in a narrow conversation";
        let mut chat = Chat::new(model::presets()[1].clone());
        chat.append(
            Role::Agent,
            &format!(
                "Before the tables.\n\n\
                 | Item | Description |\n| --- | --- |\n| Entry | {description} |\n\n\
                 | One | Two | Three | Four |\n| --- | --- | --- | --- |\n\
                 | First | Second | Third | Fourth |\n\nAfter the tables."
            ),
        );
        let mut cache = CommonMarkCache::default();
        let mut layout = TranscriptLayout::default();
        let output = context.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(320.0, 620.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    transcript(ui, &chat, None, &mut cache, &mut layout);
                });
            },
        );
        let measured = layout.messages[0].unwrap().size;
        assert!(measured.x <= 320.0, "{measured:?}");
        for value in [
            "Before the tables.",
            "Description",
            "Entry",
            "After the tables.",
        ] {
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|shape| text_position(&shape.shape, value).is_some()),
                "{value}"
            );
        }
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == description && text.galley.rows.len() > 1)
        }));
    }

    #[test]
    fn cached_prompts_preserve_the_active_prompt_and_scroll_height() {
        let ctx = render_context();
        let mut chat = Chat::new(model::presets()[1].clone());
        for i in 0..20 {
            chat.append(Role::User, &format!("Question {i}: how does this work?"));
            if i == 0 {
                for _ in 0..3 {
                    chat.items_mut().push(Item::Tool(Arc::new(model::Tool {
                        status: "completed".into(),
                        ..Default::default()
                    })));
                }
            }
            chat.append(Role::Agent, "A paragraph with **Markdown**.");
        }
        let mut cache = CommonMarkCache::default();
        let mut layout = TranscriptLayout::default();
        let mut frame = |layout: &mut TranscriptLayout| {
            let mut result = (None, 0.0);
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(720.0, 600.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_clip_rect(ui.clip_rect().translate(vec2(0.0, 1200.0)));
                    result.0 = messages(ui, &chat, None, &mut cache, layout, None);
                    result.1 = ui.min_rect().height();
                });
            });
            result
        };
        let first = frame(&mut layout);
        assert!(first.0.is_some_and(|index| index > 0));
        assert!(matches!(layout.messages[0].unwrap().text, Some((Role::User, _))));
        assert_eq!(frame(&mut layout), first);
    }

    #[test]
    fn offscreen_answers_keep_geometry_when_scrolling_and_streaming() {
        let context = render_context();
        let mut chat = Chat::new(model::presets()[1].clone());
        chat.append(
            Role::Agent,
            &"A paragraph with **Markdown**.\n\n".repeat(20),
        );
        chat.append(Role::User, "Follow-up");
        chat.append(Role::Agent, "Second answer");

        let mut markdown = CommonMarkCache::default();
        let render = |chat: &Chat,
                      layout: &mut TranscriptLayout,
                      markdown: &mut CommonMarkCache,
                      visible_top| {
            let mut height = 0.0;
            let _ = context.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    height = ui
                        .scope(|ui| {
                            let mut clip = ui.clip_rect();
                            clip.min.y = visible_top;
                            clip.max.y = visible_top + 200.0;
                            ui.set_clip_rect(clip);
                            messages(ui, chat, None, markdown, layout, None);
                        })
                        .response
                        .rect
                        .height();
                });
            });
            height
        };
        let mut layout = TranscriptLayout::default();
        let first = render(&chat, &mut layout, &mut markdown, 0.0);
        assert_eq!(render(&chat, &mut layout, &mut markdown, 1000.0), first);

        chat.append(Role::Agent, &"\n\nA streaming paragraph.".repeat(10));
        let streamed = render(&chat, &mut layout, &mut markdown, 1000.0);
        assert!(streamed > first);
        assert_eq!(render(&chat, &mut layout, &mut markdown, 0.0), streamed);
    }

    fn text_position(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                Some(shape.pos + shape.galley.size() * 0.5)
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_position(shape, text)),
            _ => None,
        }
    }

    #[test]
    fn prompt_rail_jumps_to_sent_messages_and_the_end_of_the_chat() {
        let context = render_context();
        let mut chat = Chat::new(model::presets()[1].clone());
        chat.append(Role::User, "First prompt");
        let answer = "A paragraph in the response.\n\n".repeat(25);
        chat.append(Role::Agent, &answer);
        chat.append(Role::Thought, "Not a prompt");
        chat.items_mut().push(Item::Text {
            role: Role::User,
            text: String::new(),
            files: vec![model::MessageFile::Name("reference.txt".into())],
        });
        chat.append(Role::Agent, &answer);
        chat.append(Role::User, "Latest prompt");
        chat.append(Role::Agent, "Short final answer");
        chat.append(Role::Notice, "End of transcript");
        let mut markdown = CommonMarkCache::default();
        let mut layout = TranscriptLayout::default();
        let mut render = |events| {
            context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(380.0, 240.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript(ui, &chat, None, &mut markdown, &mut layout);
                    });
                },
            )
        };
        let _ = render(vec![]);
        let initial = render(vec![]);
        let dots: Vec<_> = initial
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle) if circle.center.x < 38.0 => Some(circle.center),
                _ => None,
            })
            .collect();
        assert_eq!(dots.len(), 3);
        let visible_text = |output: &egui::FullOutput, text| {
            output.shapes.iter().any(|shape| {
                text_position(&shape.shape, text)
                    .is_some_and(|position| shape.clip_rect.contains(position))
            })
        };
        let selected_dot = |output: &egui::FullOutput| {
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Circle(circle) if circle.center.x < 38.0 && circle.fill == mint() => {
                    Some(circle.center)
                }
                _ => None,
            })
        };
        assert!(visible_text(&initial, "End of transcript"));
        assert_eq!(selected_dot(&initial), Some(dots[2]));
        let arrow = dots[2] + (dots[2] - dots[1]);
        for (pos, label, selected) in [
            (dots[0], "First prompt", dots[0]),
            (dots[1], "reference.txt", dots[1]),
            (arrow, "End of transcript", dots[2]),
        ] {
            assert!(!visible_text(&render(vec![]), label));
            let _ = render(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let _ = render(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            let _ = render(vec![]);
            let output = render(vec![]);
            assert!(visible_text(&output, label), "{label} is not visible");
            assert_eq!(selected_dot(&output), Some(selected), "{label}");
        }

        for (delta, text, selected) in [
            (3000.0, "First prompt", dots[0]),
            (-3000.0, "End of transcript", dots[2]),
        ] {
            let _ = render(vec![
                egui::Event::PointerMoved(egui::pos2(200.0, 120.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, delta),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            for _ in 0..20 {
                let _ = render(vec![]);
            }
            let output = render(vec![]);
            assert!(visible_text(&output, text), "{text} is not visible");
            assert_eq!(selected_dot(&output), Some(selected), "{text}");
        }
    }

    #[test]
    fn model_search_filters_choices_and_the_whole_row_selects() {
        let context = render_context();
        let options = [acp::Config {
            id: "model".into(),
            name: "Model".into(),
            current: "sol".into(),
            choices: vec![
                ("sol".into(), "GPT-6.2 Sol".into()),
                ("astra".into(), "GPT-6.2 Astra".into()),
                ("haiku".into(), "Claude Haiku 4.5".into()),
            ],
            category: Some("model".into()),
        }];
        let render = |events| {
            let mut selected = None;
            let output = context.run(
                egui::RawInput {
                    focused: true,
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(280.0, 360.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(290.0);
                        selected = model_search(ui, &options[0], 160.0);
                    });
                },
            );
            (output, selected)
        };
        let position = |output: &egui::FullOutput, text| {
            output
                .shapes
                .iter()
                .find_map(|shape| text_position(&shape.shape, text))
        };
        let click = |pos| {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(vec![egui::Event::PointerMoved(pos), pointer(true)]);
            render(vec![pointer(false)])
        };
        let (initial, _) = render(Vec::new());
        let trigger = position(&initial, "GPT-6.2 Sol").unwrap();
        let search_hint = tr("Поиск модели…", "Search models…");
        assert!(position(&initial, search_hint).is_none());
        assert!(position(&initial, "GPT-6.2 Astra").is_none());
        click(trigger);
        let (open, _) = render(vec![]);
        assert_eq!(position(&open, "GPT-6.2 Sol"), Some(trigger));
        let field_y = position(&open, search_hint).unwrap().y;
        render(vec![egui::Event::Text("ASTRA gpt".into())]);
        let (filtered, _) = render(vec![]);
        assert_eq!(position(&filtered, "ASTRA gpt").unwrap().y, field_y);
        assert_eq!(position(&filtered, "GPT-6.2 Sol"), Some(trigger));
        assert!(position(&filtered, "Claude Haiku 4.5").is_none());
        let astra = position(&filtered, "GPT-6.2 Astra").unwrap();
        let (_, selected) = click(egui::pos2(235.0, astra.y));
        assert_eq!(selected, Some(("model".into(), "astra".into())));

        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        click(trigger);
        render(vec![egui::Event::Text("haiku".into())]);
        let (closed, _) = render(vec![key(Key::Escape)]);
        assert!(position(&closed, "Claude Haiku 4.5").is_none());

        assert!(render(vec![key(Key::Enter)]).1.is_none());
        let (open, _) = render(vec![]);
        assert!(position(&open, search_hint).is_some());
        assert!(position(&open, "Claude Haiku 4.5").is_some());
        render(vec![egui::Event::Text("gpt".into())]);
        render(vec![key(Key::ArrowDown)]);
        render(vec![key(Key::ArrowDown)]);
        let (_, selected) = render(vec![key(Key::Enter)]);
        assert_eq!(selected, Some(("model".into(), "astra".into())));

        click(trigger);
        click(egui::pos2(16.0, 16.0));
        let (closed, _) = render(vec![]);
        assert!(position(&closed, search_hint).is_none());
        assert!(position(&closed, "GPT-6.2 Astra").is_none());
    }

    #[test]
    fn session_settings_values_are_selectable_without_expanding_sections() {
        let context = egui::Context::default();
        fonts(&context);
        let options = [
            acp::Config {
                id: "model".into(),
                name: "Model".into(),
                current: "sol".into(),
                choices: vec![("sol".into(), "GPT Sol".into())],
                category: Some("model".into()),
            },
            acp::Config {
                id: "effort".into(),
                name: "Reasoning effort".into(),
                current: "medium".into(),
                choices: vec![("medium".into(), "Medium".into()), ("high".into(), "High".into())],
                category: None,
            },
            acp::Config {
                id: "fast".into(),
                name: "Fast".into(),
                current: true.into(),
                choices: Vec::new(),
                category: None,
            },
        ];
        let render = |events| {
            let mut selected = None;
            let output = context.run(egui::RawInput { events, focused: true, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    selected = session_settings(ui, &options, Some(0));
                });
            });
            (output, selected)
        };
        let click = |pos| {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            render(vec![egui::Event::PointerMoved(pos), pointer(true)]);
            render(vec![pointer(false)])
        };
        render(vec![]);
        click(egui::pos2(24.0, 24.0));
        let (menu, _) = render(vec![]);
        let position = |text| {
            menu.shapes.iter().find_map(|shape| text_position(&shape.shape, text))
        };
        assert!(position("GPT Sol").is_none());
        let (_, selected) = click(position("High").unwrap());
        assert_eq!(selected, Some(("effort".into(), "high".into())));
        click(egui::pos2(24.0, 24.0));
        render(vec![]);
        let (_, selected) = click(egui::pos2(260.0, position("Fast").unwrap().y));
        assert_eq!(selected, Some(("fast".into(), false.into())));
        assert!(!egui::Popup::is_any_open(&context));
    }

    #[test]
    fn provider_dropdown_can_change_an_existing_chat() {
        let context = render_context();
        let mut chat = Chat::new(model::presets()[1].clone());
        chat.append(Role::User, "Existing conversation");
        let runtime = Runtime::default();
        let render = |events| {
            let mut selected = None;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(650.0, 500.0),
                )),
                events,
                focused: true,
                ..Default::default()
            };
            let output = context.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(agent) = provider_picker(ui, &chat, &runtime, &[], 134.0) {
                        selected = Some(agent.id);
                    }
                });
            });
            (output, selected)
        };
        let center = |output: &egui::FullOutput, text| {
            output
                .shapes
                .iter()
                .find_map(|shape| text_position(&shape.shape, text))
                .unwrap_or_else(|| panic!("{text} is not visible"))
        };
        let click = |pos| {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(vec![egui::Event::PointerMoved(pos), pointer(true)]);
            render(vec![pointer(false)])
        };
        let (initial, _) = render(Vec::new());
        click(center(&initial, "GitHub Copilot"));
        let (menu, _) = render(Vec::new());
        let (_, selected) = click(center(&menu, "Cursor"));
        assert_eq!(selected.as_deref(), Some("cursor"));
    }

    #[test]
    fn tool_disclosure_uses_the_gutter_without_changing_card_width() {
        for width in [320.0, 960.0] {
            let context = render_context();
            let tools = [
                model::Tool {
                    title: "Short tool title".into(),
                    ..Default::default()
                },
                model::Tool {
                    title: "Long tool title ".repeat(20),
                    content: vec![ToolContent::Text("Tool output".into())],
                    ..Default::default()
                },
            ];
            let render = |events| {
                let mut ids = Vec::new();
                let output = context.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 420.0),
                        )),
                        focused: true,
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            Frame::new()
                                .inner_margin(Margin::same(TOOL_DISCLOSURE_GUTTER))
                                .show(ui, |ui| {
                                    centered(ui, CHAT_WIDTH, TOOL_DISCLOSURE_GUTTER, |ui| {
                                        for (index, tool) in tools.iter().enumerate() {
                                            ui.push_id(index, |ui| {
                                                ids.push(ui.make_persistent_id("tool-details"));
                                                tool_card(ui, tool);
                                            });
                                        }
                                    });
                                });
                        });
                    },
                );
                (output, ids)
            };
            let (output, ids) = render(Vec::new());
            let cards: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == well_color() => Some(rect.rect),
                    _ => None,
                })
                .collect();
            assert_eq!(cards.len(), 2);
            assert_eq!(cards[0].x_range(), cards[1].x_range());
            assert!(context.read_response(ids[0].with("toggle")).is_none());
            let toggle = context.read_response(ids[1].with("toggle")).unwrap();
            assert!(toggle.rect.right() < cards[1].left());
            assert_eq!(toggle.interact_rect, toggle.rect);

            let click = |pos| {
                render(vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    render(vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }]);
                }
            };
            let is_open = || {
                egui::collapsing_header::CollapsingState::load(&context, ids[1])
                    .unwrap()
                    .is_open()
            };
            click(toggle.rect.center());
            assert!(is_open());
            click(egui::pos2(cards[1].left() + 50.0, toggle.rect.center().y));
            assert!(!is_open());
        }
    }

    #[test]
    fn wide_content_cannot_expand_centered_column() {
        let context = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1300.0, 740.0));
        let _ = context.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.available_rect_before_wrap();
                    centered(ui, CHAT_WIDTH, 0, |column| {
                        assert!(column.clip_rect().width() <= CHAT_WIDTH);
                        column.allocate_space(vec2(5000.0, 24.0));
                    });
                    assert!(ui.min_rect().right() <= before.right() + 1.0);
                });
            },
        );
    }
}

fn user_message(ui: &mut Ui, text: &str, files: &[model::MessageFile]) {
    let inline = inline_files(text, files, model::MessageFile::inline_at);
    if !inline.is_empty() {
        let mut job = LayoutJob::default();
        let mut slots = Vec::with_capacity(inline.len());
        let mut start = 0;
        let mut position = 0;
        for (offset, file) in inline {
            let segment = &text[start..offset];
            append_text(ui, &mut job, segment);
            position += segment.chars().count();
            slots.push((position, file));
            append_attachment(&mut job, ui.available_width());
            position += 1;
            start = offset;
        }
        append_text(ui, &mut job, &text[start..]);
        job.wrap.max_width = ui.available_width();
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let response = ui.add(egui::Label::new(galley.clone()).selectable(true));
        for (position, file) in slots {
            let rect = attachment_rect(&galley, response.rect.min, position);
            paint_attachment(
                ui,
                ui.painter(),
                rect,
                file.name(),
                file.is_directory(),
                false,
            );
            let rect = rect.intersect(ui.clip_rect());
            if rect.is_positive() && ui.is_rect_visible(rect) {
                ui.interact(rect, response.id.with(position), Sense::hover())
                    .on_hover_ui(|ui| {
                        attachment_preview(ui, file.name(), file.preview(), file.preview_text(), file.is_directory());
                    });
            }
        }
    } else if !text.is_empty() {
        ui.add(
            egui::Label::new(RichText::new(text).color(text_color()))
                .wrap()
                .selectable(true),
        );
    }
}

fn messages(
    ui: &mut Ui,
    chat: &Chat,
    runtime: Option<&Runtime>,
    cache: &mut CommonMarkCache,
    layout: &mut TranscriptLayout,
    jump: Option<usize>,
) -> Option<usize> {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    let geometry = (chat.id, ui.available_width(), ui.ctx().pixels_per_point());
    if layout.geometry != Some(geometry) {
        layout.geometry = Some(geometry);
        layout.messages.clear();
    }
    layout.messages.resize(chat.items.len(), None);
    let visible = ui.clip_rect().expand(96.0);
    let prompt_line = ui.clip_rect().top() + f32::from(TRANSCRIPT_MARGIN_Y) + 12.0;
    // Tool and plan updates can rewrite any row after the most recent prompt.
    let current_turn = chat
        .items
        .iter()
        .rposition(|item| matches!(item, Item::Text { role: Role::User, .. }))
        .unwrap_or(0);
    let mut current_prompt = None;
    let mut grouped_until = 0;
    for (index, item) in chat.items.iter().enumerate() {
        if index < grouped_until {
            continue;
        }
        let message = match item {
            Item::Text { role: Role::Thought, .. } => continue,
            Item::Text { role, text, .. } => Some((*role, text.len())),
            _ => None,
        };
        let mut cacheable = index < current_turn || !matches!(item, Item::Tool(_) | Item::Plan(_));
        if cacheable
            && jump != Some(index)
            && let Some(measured) = layout.messages[index]
            && measured.text == message
        {
            let rect = egui::Rect::from_min_size(ui.next_widget_position(), measured.size);
            if rect.bottom() < visible.top() || rect.top() > visible.bottom() {
                if matches!(message, Some((Role::User, _)))
                    && (current_prompt.is_none() || rect.top() <= prompt_line)
                {
                    current_prompt = Some(index);
                }
                grouped_until = measured.end;
                ui.advance_cursor_after_rect(rect);
                continue;
            }
        }
        grouped_until = index + 1;
        let response = ui.push_id(index, |ui| match item {
            Item::AgentChanged(name) => {
                ui.horizontal(|ui| {
                    ui.colored_label(mint(), tr("Агент переключён", "Agent switched"));
                    ui.add(egui::Label::new(RichText::new(name).color(quiet_color())).truncate());
                });
            }
            Item::Text {
                role: Role::User,
                text,
                files,
            } => {
                ui.add_space(6.0);
                let mut width = ui.available_width().min(USER_MESSAGE_WIDTH);
                if files.is_empty() && text.len() < 256 && !text.contains('\n') {
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let line = ui.painter().layout_no_wrap(text.clone(), font, text_color());
                    width = width.min(line.size().x.ceil() + 30.0);
                }
                let message = ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(width);
                            Frame::new()
                                .fill(side_color())
                                .corner_radius(16)
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    user_message(ui, text, files);
                                });
                        },
                    );
                });
                if current_prompt.is_none() || message.response.rect.top() <= prompt_line {
                    current_prompt = Some(index);
                }
                if jump == Some(index) {
                    message.response.scroll_to_me(Some(Align::Min));
                }
                let actions = ui.available_rect_before_wrap();
                let hover = message.response.rect.union(egui::Rect::from_min_size(actions.min, vec2(actions.width(), 32.0)));
                if ui.rect_contains_pointer(hover) {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
                        if icon(ui, Icon::Edit, tr("Изменить в новой ветке", "Edit in a new branch"), 28.0).clicked() {
                            layout.edit = Some(index);
                        }
                        if icon(ui, Icon::Copy, tr("Скопировать", "Copy"), 28.0).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                } else {
                    ui.add_space(28.0 + ui.spacing().item_spacing.y);
                }
            }
            Item::Text {
                role: Role::Agent,
                text,
                ..
            } => {
                ui.scope(|ui| {
                    let style = ui.style_mut();
                    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text_color());
                    style.visuals.code_bg_color = well_color();
                    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line_color());
                    style.spacing.item_spacing.y = layout.gap.unwrap_or(12.0);
                    if let Some(font) = style.text_styles.get(&egui::TextStyle::Name("reply".into())).cloned() {
                        style.text_styles.insert(egui::TextStyle::Body, font);
                    }
                    style.text_styles.insert(
                        egui::TextStyle::Heading,
                        egui::FontId::new(19.0, egui::FontFamily::Name("semibold".into())),
                    );
                    style
                        .text_styles
                        .insert(egui::TextStyle::Monospace, egui::FontId::monospace(13.0));
                    super::markdown::show(ui, cache, text);
                });
                ui.horizontal(|ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(18.0, 28.0), Sense::hover());
                    glyph(ui, Icon::Aero, mark.center(), 16.0, mint());
                    if ui.rect_contains_pointer(egui::Rect::from_min_max(ui.min_rect().left_top() - vec2(0.0, 50.0),
                        ui.max_rect().right_top() + vec2(0.0, 32.0)))
                        && icon(ui, Icon::Copy, tr("Скопировать ответ", "Copy response"), 28.0).clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                });
                ui.add_space(14.0);
            }
            Item::Text { role: Role::Thought, .. } => {}
            Item::Text {
                role: Role::Notice,
                text,
                ..
            } => {
                ui.label(RichText::new(text).color(quiet_color()).small());
            }
            Item::Tool(tool) => {
                let count = chat.items[index..].iter()
                    .take_while(|item| matches!(item, Item::Tool(t) if t.status == "completed"))
                    .count();
                if count >= 3 {
                    grouped_until = index + count;
                    let summary = format!("{}: {count}", tr("Выполнено действий", "Completed actions"));
                    let group = egui::CollapsingHeader::new(RichText::new(summary).color(quiet_color()))
                        .id_salt("completed-tools")
                        .icon(disclosure_chevron)
                        .show(ui, |ui| {
                            for (offset, item) in chat.items[index..grouped_until].iter().enumerate() {
                                if let Item::Tool(t) = item {
                                    ui.push_id(offset, |ui| tool_card(ui, t));
                                }
                            }
                        });
                    cacheable &= group.fully_closed() && !group.header_response.changed();
                } else {
                    let collapsed = tool_card(ui, tool);
                    cacheable &= collapsed;
                }
            }
            Item::Plan(steps) => {
                Frame::new()
                    .fill(well_color())
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(semibold(tr("План", "Plan")).small().color(quiet_color()));
                        for step in steps {
                            ui.horizontal_top(|ui| {
                                status_mark(ui, &step.status);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&step.content)
                                            .color(text_color().gamma_multiply(0.85)),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    });
            }
        });
        if jump == Some(index) && matches!(message, Some((Role::Agent, _))) {
            response.response.scroll_to_me(Some(Align::Min));
        }
        layout.messages[index] = cacheable.then_some(MeasuredRow {
            text: message,
            end: grouped_until,
            size: response.response.rect.size(),
        });
    }
    if let Some(runtime) = runtime {
        super::subagents::root_messages(ui, runtime, chat.session.as_deref());
        if runtime.prompt_in_flight() {
            let latest = chat.items.iter().rev().take_while(|item| !matches!(item, Item::Text { role: Role::User, .. }))
                .find_map(|item| match item {
                    Item::Tool(tool) if matches!(tool.status.as_str(), "in_progress" | "pending") => Some(tool.title.as_str()),
                    _ => None,
                });
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(mint()));
                if let Some(start) = runtime.started {
                    let seconds = start.elapsed().as_secs();
                    ui.monospace(format!("{}:{:02}", seconds / 60, seconds % 60));
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                }
                let label = if runtime.cancelling { tr("Остановка", "Stopping") }
                    else if runtime.needs_input() { tr("Ждём вашего решения", "Waiting for input") }
                    else if runtime.connecting { tr("Подключение", "Connecting") }
                    else { latest.unwrap_or(tr("Агент работает", "Agent working")) };
                ui.add(egui::Label::new(RichText::new(label).color(quiet_color())).truncate()).on_hover_text(label);
            });
        }
        live(ui, runtime);
    }
    current_prompt
}

// Only fully collapsed cards have a stable height while offscreen.
fn tool_card(ui: &mut Ui, tool: &model::Tool) -> bool {
    let title = if tool.title.is_empty() {
        tr("Вызов инструмента", "Tool call")
    } else {
        &tool.title
    };
    let left = ui.next_widget_position().x;
    let id = ui.make_persistent_id("tool-details");
    Frame::new()
        .fill(well_color())
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                status_mark(ui, &tool.status);
                let width = ui
                    .painter()
                    .layout_no_wrap(
                        title.to_owned(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        quiet_color(),
                    )
                    .size()
                    .x;
                let long = width > ui.available_width();
                let expandable = long || !tool.content.is_empty();
                let mut label = egui::Label::new(RichText::new(title).color(quiet_color())).truncate();
                if expandable {
                    label = label.sense(Sense::click());
                }
                let response = ui.add(label);
                if expandable {
                    response.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
                    menu::show(&response, Placement::Context, 244.0, |menu| {
                        if menu.add(menu::action(Icon::Copy, tr("Скопировать название", "Copy title"))).clicked() {
                            menu.ui.ctx().copy_text(title.to_owned());
                        }
                    });
                }
                (long, expandable, response.clicked())
            });
            let (long, expandable, title_clicked) = header.inner;
            if !expandable {
                return true;
            }

            let mut state =
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            let rect = egui::Rect::from_x_y_ranges(
                (left - f32::from(TOOL_DISCLOSURE_GUTTER))..=(left - 2.0),
                header.response.rect.y_range(),
            );
            let toggle = ui.interact(rect, id.with("toggle"), Sense::click());
            if toggle.clicked() || title_clicked {
                state.toggle(ui);
            }
            let label = if state.is_open() {
                tr("Свернуть подробности", "Collapse details")
            } else {
                tr("Развернуть подробности", "Expand details")
            };
            toggle.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
            });
            let toggle = toggle
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label);
            let openness = state.openness(ui.ctx());
            disclosure_chevron(ui, openness, &toggle);
            state.show_body_unindented(ui, |ui| {
                if long {
                    code(ui, title, quiet_color());
                }
                tool_details(ui, &tool.content);
            });
            !state.is_open() && openness == 0.0
        })
        .inner
}

fn tool_details(ui: &mut Ui, details: &[ToolContent]) {
    for detail in details {
        match detail {
            ToolContent::Text(text) => code(ui, text, text_color()),
            ToolContent::Diff { path, old, new } => {
                ui.add(
                    egui::Label::new(RichText::new(path).monospace().color(quiet_color()))
                        .wrap()
                        .selectable(true),
                );
                if let Some(old) = old {
                    code(ui, old, red_color());
                }
                code(ui, new, mint());
            }
        }
    }
}

fn code(ui: &mut Ui, text: &str, color: egui::Color32) {
    Frame::new()
        .fill(well_color())
        .corner_radius(5)
        .inner_margin(Margin::same(9))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                if icon(ui, Icon::Copy, tr("Скопировать", "Copy"), 22.0).clicked() {
                    ui.ctx().copy_text(text.to_owned());
                }
                ui.add(
                    egui::Label::new(RichText::new(text).monospace().color(color))
                        .wrap()
                        .selectable(true),
                );
            });
        });
}

fn live(ui: &mut Ui, runtime: &Runtime) {
    if let Some(tool) = runtime.installing {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(13.0).color(mint()));
            ui.label(
                RichText::new(format!("{} {tool}…", tr("Устанавливаем", "Installing")))
                    .color(quiet_color()),
            );
        });
    }
    if let Some(error) = &runtime.error {
        ui.add(
            egui::Label::new(RichText::new(error).color(red_color()))
                .wrap()
                .selectable(true),
        );
    }
    if let Some((methods, message)) = &runtime.auth {
        ui.label(RichText::new(message).color(quiet_color()));
        ui.horizontal_wrapped(|ui| {
            for method in methods {
                if ui.button(&method.name).clicked()
                    && let Some(connection) = &runtime.connection
                {
                    connection.send(Action::Authenticate(Some(method.id.clone())));
                }
            }
            if ui.button(tr("Проверить вход", "Check sign-in")).clicked()
                && let Some(connection) = &runtime.connection
            {
                connection.send(Action::Authenticate(None));
            }
        });
    }
    for request in runtime
        .permissions
        .iter()
        .filter(|request| request.child.is_none())
    {
        permission_card(ui, runtime.connection.as_ref(), request);
    }
}

pub(super) fn permission_card(
    ui: &mut Ui,
    connection: Option<&acp::Connection>,
    request: &acp::Permission,
) {
    ui.push_id(request.ticket, |ui| {
        Frame::new()
            .fill(well_color())
            .stroke(Stroke::new(1.0_f32, line_color()))
            .corner_radius(8)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(semibold(
                    request.call["title"]
                        .as_str()
                        .unwrap_or(tr("Запрос разрешения", "Permission request")),
                ));
                let details = acp::tool_content(&request.call["content"]);
                if !details.is_empty() {
                    tool_details(ui, &details);
                } else if let Some(input) = request
                    .call
                    .get("rawInput")
                    .filter(|input| !input.is_null())
                {
                    code(
                        ui,
                        &serde_json::to_string_pretty(input).unwrap_or_default(),
                        quiet_color(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    for choice in &request.choices {
                        let text =
                            RichText::new(&choice.name).color(if choice.kind == "allow_once" {
                                mint()
                            } else {
                                text_color()
                            });
                        if ui.add(Button::new(text)).clicked()
                            && let Some(connection) = connection
                        {
                            connection.send(Action::Permission(
                                request.ticket,
                                Some(choice.option_id.clone()),
                            ));
                        }
                    }
                    if icon(
                        ui,
                        Icon::Close,
                        tr("Отменить запрос", "Dismiss request"),
                        28.0,
                    )
                    .clicked()
                        && let Some(connection) = connection
                    {
                        connection.send(Action::Permission(request.ticket, None));
                    }
                });
            });
    });
}
