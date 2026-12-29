use super::{Aero, Command, chrome::*};
use crate::{
    locale::tr,
    model::{Item, Role},
};
use eframe::egui::{
    self, Align, Context, FontFamily, Key, Layout, RichText, Sense, ViewportCommand as Window, vec2,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use uuid::Uuid;

const TITLE_BAR_HEIGHT: f32 = 40.0;

#[derive(Default)]
pub(super) struct Desktop {
    pub palette: bool,
    pub find: bool,
    focus: bool,
    query: String,
    cursor: usize,
    entries: Option<Vec<(String, Action)>>,
    pub(super) history_matches: std::collections::HashMap<Uuid, HistoryMatch>,
    toasts: VecDeque<Toast>,
    custom: Option<bool>,
}

impl Desktop {
    pub(super) fn invalidate_commands(&mut self) {
        self.entries = None;
    }

    pub fn open(&mut self, find: bool) {
        self.entries = None;
        self.find = find;
        self.palette = !find;
        self.query.clear();
        self.cursor = 0;
        self.focus = true;
    }

    pub(super) fn toast(&mut self, notice: Notice, detail: String, target: Option<(Uuid, Uuid)>) {
        self.toasts
            .retain(|toast| toast.notice != notice || toast.target != target);
        if self.toasts.len() == 3 {
            self.toasts.pop_front();
        }
        self.toasts.push_back(Toast {
            id: Uuid::new_v4(),
            notice,
            detail,
            target,
            expires: Instant::now()
                + Duration::from_secs(if notice == Notice::NeedsInput { 12 } else { 7 }),
            paused: None,
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Notice {
    NeedsInput,
    Finished,
    AllDone,
    Archived,
    Updated,
}

impl Notice {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::NeedsInput => tr("Требуется ваше решение", "Your input is needed"),
            Self::Finished => tr("Агент завершил работу", "The agent has finished"),
            Self::AllDone => tr("Все агенты завершили работу", "All agents have finished"),
            Self::Archived => tr("Чат в архиве", "Chat archived"),
            Self::Updated => tr("Обновление готово", "Update ready"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::NeedsInput => Icon::Alert,
            Self::Archived => Icon::Archive,
            Self::Updated => Icon::Refresh,
            Self::Finished | Self::AllDone => Icon::Check,
        }
    }
}

struct Toast {
    id: Uuid,
    notice: Notice,
    detail: String,
    target: Option<(Uuid, Uuid)>,
    expires: Instant,
    paused: Option<Instant>,
}

impl Toast {
    fn hold(&mut self, now: Instant, engaged: bool) {
        if engaged {
            self.paused.get_or_insert(now);
        } else if let Some(since) = self.paused.take() {
            self.expires += now - since;
        }
    }

    fn card(
        &self,
        ui: &mut egui::Ui,
        actionable: bool,
    ) -> (egui::Response, Option<egui::Response>, bool) {
        let card = egui::Frame::new()
            .fill(well_color())
            .corner_radius(12)
            .shadow(ui.visuals().popup_shadow)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    ui.painter().rect_filled(rect, 8, side_color());
                    let color = if self.notice == Notice::NeedsInput {
                        warning_color()
                    } else {
                        mint()
                    };
                    glyph(ui, self.notice.icon(), rect.center(), 17.0, color);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let close = icon(
                            ui,
                            Icon::Close,
                            tr("Закрыть уведомление", "Dismiss notification"),
                            28.0,
                        );
                        let action = ui
                            .with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        semibold(self.notice.title())
                                            .size(14.0)
                                            .color(text_color()),
                                    )
                                    .wrap(),
                                );
                                let mut body = egui::text::LayoutJob::simple(
                                    self.detail.clone(),
                                    egui::FontId::proportional(13.0),
                                    quiet_color(),
                                    ui.available_width(),
                                );
                                body.wrap.max_rows = 2;
                                let body = ui.painter().layout_job(body);
                                let elided = body.elided;
                                let response = ui.label(body);
                                if elided {
                                    response.on_hover_text(&self.detail);
                                }
                                actionable.then(|| {
                                    let label = if self.notice == Notice::Archived {
                                        tr("Восстановить чат", "Restore chat")
                                    } else {
                                        tr("Перейти к чату", "Go to chat")
                                    };
                                    ui.add(
                                        egui::Button::new(RichText::new(label).color(mint()))
                                            .small()
                                            .min_size(vec2(0.0, 28.0))
                                            .frame_when_inactive(false),
                                    )
                                })
                            })
                            .inner;
                        (close, action)
                    })
                    .inner
                })
                .inner
            });
        let (close, action) = card.inner;
        (close, action, card.response.contains_pointer())
    }
}

enum Action {
    Run(Command),
    Git,
    Terminal,
    Files,
    Sidebar,
    History,
    Search,
    Find,
    Jump(Uuid, usize),
}

fn match_range(text: &str, query: &str) -> Option<std::ops::Range<usize>> {
    let lower = text.to_lowercase();
    let start = lower.find(query)?;
    let end = start + query.len();
    if text.is_ascii() {
        return Some(start..end);
    }
    // Lowercasing can change the byte length of a character (e.g. İ).
    let mut offset = 0;
    let mut first = None;
    for (index, ch) in text.char_indices() {
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if offset > start {
            first.get_or_insert(index);
        }
        if offset >= end {
            return Some(first?..index + ch.len_utf8());
        }
    }
    None
}

#[test]
fn search_preserves_original_character_boundaries() {
    let text = "İ — Привет";
    assert_eq!(&text[match_range(text, "привет").unwrap()], "Привет");
    assert_eq!(&text[match_range(text, "i").unwrap()], "İ");
}

#[test]
fn find_wraps_to_offscreen_result_and_refreshes_after_new_messages() {
    let ctx = Context::default();
    let mut app = Aero::with_state(&ctx, Default::default(), None, None);
    app.apply(Command::NewStandalone);
    let id = app.state.selected.unwrap();
    let chat = app.chat_mut(id).unwrap();
    for i in 0..50 {
        chat.append(Role::User, &format!("Question {i}"));
        chat.append(Role::Agent, "Answer");
    }
    app.desktop.open(true);
    app.desktop.query = "question".into();
    let frame = |app: &mut Aero, key: Option<Key>| {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(680.0, 480.0),
                )),
                events: key
                    .into_iter()
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    })
                    .collect(),
                ..Default::default()
            },
            |ctx| app.command_list(ctx),
        );
    };
    frame(&mut app, None);
    app.chat_mut(id).unwrap().append(Role::User, "New question");
    app.changed();
    frame(&mut app, Some(Key::ArrowUp));
    frame(&mut app, Some(Key::Enter));
    assert_eq!(app.transcript_layout.jump, Some((id, 100)));
}

#[test]
fn archiving_offers_restore_even_when_a_newer_notification_arrives() {
    let ctx = Context::default();
    let mut app = Aero::with_state(&ctx, Default::default(), None, None);
    app.apply(Command::NewStandalone);
    let project = app.state.active_project.unwrap();
    let id = app.state.selected.unwrap();
    app.chat_mut(id).unwrap().title = "Archived preview".into();
    app.apply(Command::Archive(project, id));
    app.desktop
        .toast(Notice::Updated, "Aero preview update".into(), None);
    let render = |app: &mut Aero, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(680.0, 480.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.overlays(ctx),
        )
    };
    render(&mut app, Vec::new());
    let visible = render(&mut app, Vec::new());
    let position = |label: &str| {
        visible.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
    };
    assert!(position("Aero preview update").is_some());
    assert!(position("Archived preview").is_some());
    let pos = position(tr("Восстановить чат", "Restore chat")).expect("archive action is visible");
    render(&mut app, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        render(
            &mut app,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    assert_eq!(app.state.selected, Some(id));
    assert!(!app.chat_mut(id).unwrap().archived);
}

impl Aero {
    pub(super) fn title_bar(&mut self, ctx: &Context) {
        let custom = self.state.settings.custom_title;
        if self.desktop.custom != Some(custom) {
            ctx.send_viewport_cmd(Window::Decorations(!custom));
            self.desktop.custom = Some(custom);
        }
        if custom || !self.settings_view.open {
            egui::TopBottomPanel::top("workspace-bar")
                .exact_height(TITLE_BAR_HEIGHT)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(side_color())
                        .inner_margin(egui::Margin::symmetric(12, 4)),
                )
                .show(ctx, |ui| {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    if custom {
                        let drag = ui.interact(
                            ui.max_rect(),
                            ui.id().with("drag"),
                            Sense::click_and_drag(),
                        );
                        if drag.double_clicked() {
                            ctx.send_viewport_cmd(Window::Maximized(!maximized));
                        } else if drag.drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(Window::StartDrag);
                        }
                    }
                    let center = ui.max_rect().center();
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), TITLE_BAR_HEIGHT - 8.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if custom {
                                let (mark, _) =
                                    ui.allocate_exact_size(vec2(24.0, 28.0), Sense::hover());
                                glyph(ui, Icon::Aero, mark.center(), 18.0, mint());
                                ui.label(
                                    RichText::new("Aero")
                                        .family(FontFamily::Name("display".into()))
                                        .size(22.0)
                                        .color(text_color()),
                                );
                                ui.add_space(8.0);
                            }
                            if !self.settings_view.open
                                && icon(
                                    ui,
                                    Icon::Sidebar,
                                    if self.sidebar {
                                        tr("Свернуть панель (Ctrl+B)", "Collapse sidebar (Ctrl+B)")
                                    } else {
                                        tr("Развернуть панель (Ctrl+B)", "Expand sidebar (Ctrl+B)")
                                    },
                                    32.0,
                                )
                                .clicked()
                            {
                                self.sidebar = !self.sidebar;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if custom {
                                    self.window_controls(ui, maximized);
                                    ui.add_space(6.0);
                                }
                                if !self.settings_view.open {
                                    self.workspace_controls(ui, center.x);
                                }
                            });
                        },
                    );
                });
        }
        if custom && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            resize_edges(ctx);
        }
    }

    fn window_controls(&self, ui: &mut egui::Ui, maximized: bool) {
        if icon(ui, Icon::Close, tr("Закрыть окно", "Close window"), 32.0).clicked() {
            ui.ctx().send_viewport_cmd(Window::Close);
        }
        let (kind, label) = if maximized {
            (
                Icon::Restore,
                tr("Восстановить размер окна", "Restore window"),
            )
        } else {
            (Icon::Maximize, tr("Развернуть окно", "Maximize window"))
        };
        if icon(ui, kind, label, 32.0).clicked() {
            ui.ctx().send_viewport_cmd(Window::Maximized(!maximized));
        }
        if icon(ui, Icon::Minus, tr("Свернуть окно", "Minimize"), 32.0).clicked() {
            ui.ctx().send_viewport_cmd(Window::Minimized(true));
        }
    }

    fn workspace_controls(&mut self, ui: &mut egui::Ui, center_x: f32) {
        if icon_toggle(
            ui,
            Icon::Terminal,
            tr("Терминал (Ctrl+`)", "Terminal (Ctrl+`)"),
            32.0,
            self.terminal.open,
        )
        .clicked()
        {
            self.terminal.open = !self.terminal.open;
        }
        if icon_toggle(
            ui,
            Icon::Files,
            tr(
                "Файлы проекта (Ctrl+Shift+E)",
                "Project files (Ctrl+Shift+E)",
            ),
            32.0,
            self.files.open,
        )
        .clicked()
        {
            self.files.open = !self.files.open;
            self.git_view.open = false;
        }
        if self.state.selected.is_some()
            && icon(
                ui,
                Icon::Search,
                tr("Найти в чате (Ctrl+Shift+F)", "Find in chat (Ctrl+Shift+F)"),
                32.0,
            )
            .clicked()
        {
            self.desktop.open(true);
        }
        let available = ui.available_rect_before_wrap();
        let width = available.width().min(236.0);
        let label = tr("Команды и чаты (Ctrl+K)", "Commands and chats (Ctrl+K)");
        let response = if width >= 112.0 {
            let x = center_x
                .max(available.left() + width / 2.0)
                .min(available.right() - width / 2.0);
            let rect = egui::Rect::from_center_size(
                egui::pos2(x, available.center().y),
                vec2(width, 30.0),
            );
            ui.put(
                rect,
                egui::Button::new(semibold(tr("Команды   Ctrl+K", "Commands   Ctrl+K")).size(13.0))
                    .small()
                    .min_size(vec2(0.0, 30.0))
                    .truncate(),
            )
            .on_hover_text(label)
        } else {
            icon(ui, Icon::Command, label, 32.0)
        };
        if response.clicked() {
            self.desktop.open(false);
        }
    }

    pub(super) fn overlays(&mut self, ctx: &Context) {
        if self.desktop.palette || self.desktop.find {
            self.command_list(ctx);
        } else if self.dialog.is_none() {
            self.show_toasts(ctx);
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty())
            && self.state.selected.is_some()
            && !self.settings_view.open
        {
            let painter =
                ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "drop".into()));
            let rect = ctx.content_rect().shrink(16.0);
            painter.rect_filled(rect, 18, base_color().gamma_multiply(0.9));
            painter.rect_stroke(rect, 18, (2.0, mint()), egui::StrokeKind::Inside);
            glyph_for_drop(&painter, rect.center());
        }
    }

    fn show_toasts(&mut self, ctx: &Context) {
        let now = Instant::now();
        self.desktop.toasts.retain(|toast| {
            (toast.paused.is_some() || now < toast.expires)
                && toast.target.is_none_or(|(project, id)| {
                    self.state
                        .chat_groups()
                        .find(|group| group.id == project)
                        .is_some_and(|group| {
                            group.chats.iter().any(|chat| {
                                chat.id == id && (toast.notice != Notice::Archived || chat.archived)
                            })
                        })
                })
        });
        if self.desktop.toasts.is_empty() {
            return;
        }
        let mut dismissed = None;
        let mut opened = None;
        let in_settings = self.settings_view.open;
        let selected = self.state.selected;
        let top = if in_settings { 12.0 } else { 64.0 }
            + if !in_settings || self.state.settings.custom_title {
                TITLE_BAR_HEIGHT
            } else {
                0.0
            };
        egui::Area::new("toasts".into())
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, top])
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 32.0).clamp(1.0, 328.0));
                for toast in self.desktop.toasts.iter_mut().rev() {
                    ui.push_id(toast.id, |ui| {
                        let target = toast
                            .target
                            .filter(|&(_, id)| in_settings || selected != Some(id));
                        let (close, action, hover) = toast.card(ui, target.is_some());
                        toast.hold(
                            now,
                            hover
                                || close.has_focus()
                                || action.as_ref().is_some_and(egui::Response::has_focus),
                        );
                        if action.is_some_and(|response| response.clicked()) {
                            opened = target;
                            dismissed = Some(toast.id);
                        } else if close.clicked() {
                            dismissed = Some(toast.id);
                        }
                    });
                }
            });
        self.desktop.toasts.retain(|toast| {
            if toast.paused.is_none() {
                ctx.request_repaint_after(toast.expires.saturating_duration_since(now));
            }
            Some(toast.id) != dismissed
        });
        if let Some((project, id)) = opened {
            if in_settings {
                self.close_settings();
            }
            self.apply(Command::Select(project, id));
            ctx.request_repaint();
        }
    }

    fn command_entries(&self, query: &str) -> Vec<(String, Action)> {
        let find = self.desktop.find;
        let mut entries = Vec::new();
        if !find {
            entries.extend([
                (
                    tr("Новый чат", "New chat").into(),
                    Action::Run(self.new_chat_command()),
                ),
                (
                    tr("Чат без проекта", "Chat without a project").into(),
                    Action::Run(Command::NewStandalone),
                ),
                (
                    tr("Открыть папку", "Open folder").into(),
                    Action::Run(Command::Open),
                ),
                (
                    tr("Новая папка для проектов", "New folder for projects").into(),
                    Action::Run(Command::NewFolder(None)),
                ),
                (tr("Файлы проекта", "Project files").into(), Action::Files),
                (tr("Терминал", "Terminal").into(), Action::Terminal),
                (tr("Изменения Git", "Git changes").into(), Action::Git),
                (
                    tr("Показать или скрыть панель", "Toggle sidebar").into(),
                    Action::Sidebar,
                ),
                (tr("История", "History").into(), Action::History),
                (
                    tr("Поиск по истории", "Search history").into(),
                    Action::Search,
                ),
                (
                    tr("Настройки", "Settings").into(),
                    Action::Run(Command::Settings),
                ),
            ]);
            if self.state.selected.is_some() {
                entries.push((tr("Найти в чате", "Find in chat").into(), Action::Find));
            }
        }
        for project in self.state.chat_groups() {
            let label = self.state.group_label(project);
            for chat in &project.chats {
                if find && Some(chat.id) == self.state.selected && !query.is_empty() {
                    for (index, item) in chat.items.iter().enumerate() {
                        if let Item::Text {
                            role: Role::User | Role::Agent,
                            text,
                            ..
                        } = item
                            && let Some(hit) = match_range(text, query)
                        {
                            let start = text.floor_char_boundary(hit.start.saturating_sub(42));
                            let end = text.floor_char_boundary((hit.end + 100).min(text.len()));
                            entries.push((
                                text[start..end].replace(['\r', '\n'], " "),
                                Action::Jump(chat.id, index),
                            ));
                        }
                    }
                } else if !find && !chat.archived {
                    entries.push((
                        format!("{label} · {}", chat.display_title()),
                        Action::Run(Command::Select(project.id, chat.id)),
                    ));
                }
            }
        }
        if !find && !query.is_empty() {
            entries.retain(|(label, _)| label.to_lowercase().contains(query));
        }
        entries
    }

    fn command_list(&mut self, ctx: &Context) {
        let find = self.desktop.find;
        let mut chosen = None;
        let response = egui::Modal::new("command-list".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 70.0).clamp(220.0, 540.0));
            let field = ui.add(
                text_field(&mut self.desktop.query)
                    .desired_width(f32::INFINITY)
                    .hint_text(if find {
                        tr("Найти в чате", "Find in chat")
                    } else {
                        tr("Команда или чат", "Command or chat")
                    }),
            );
            let opened = std::mem::take(&mut self.desktop.focus);
            if opened {
                field.request_focus();
            }
            if field.changed() {
                self.desktop.cursor = 0;
                self.desktop.entries = None;
            }
            let query = self.desktop.query.trim().to_lowercase();
            if self.desktop.entries.is_none() {
                self.desktop.entries = Some(self.command_entries(&query));
            }
            let entries = self.desktop.entries.as_mut().unwrap();
            let count = entries.len();
            if count == 0 {
                ui.weak(if query.is_empty() {
                    tr("Введите текст сообщения", "Type part of a message")
                } else {
                    tr(
                        "Совпадений нет. Попробуйте другой запрос.",
                        "No matches. Try another search.",
                    )
                });
                return;
            }
            let down = ui.input(|i| i.key_pressed(Key::ArrowDown));
            let up = ui.input(|i| i.key_pressed(Key::ArrowUp));
            self.desktop.cursor =
                (self.desktop.cursor + usize::from(down) + if up { count - 1 } else { 0 }) % count;
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let cursor = self.desktop.cursor;
            let mut picked = enter.then_some(cursor);
            const HEIGHT: f32 = 34.0;
            let stride = HEIGHT + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.55)
                .show_rows(ui, HEIGHT, count, |ui, rows| {
                    if opened || up || down || field.changed() {
                        let top = ui.cursor().min
                            + vec2(0.0, (cursor as f32 - rows.start as f32) * stride);
                        ui.scroll_to_rect(egui::Rect::from_min_size(top, vec2(1.0, HEIGHT)), None);
                    }
                    for index in rows {
                        let label = &entries[index].0;
                        let selected = index == cursor;
                        let mut job = egui::text::LayoutJob::default();
                        let font = egui::FontId::proportional(14.0);
                        let plain = egui::TextFormat::simple(font.clone(), text_color());
                        if !query.is_empty()
                            && let Some(hit) = match_range(label, &query)
                        {
                            job.append(&label[..hit.start], 0.0, plain.clone());
                            job.append(
                                &label[hit.clone()],
                                0.0,
                                egui::TextFormat {
                                    background: mint(),
                                    color: base_color(),
                                    font_id: font,
                                    ..Default::default()
                                },
                            );
                            job.append(&label[hit.end..], 0.0, plain);
                        } else {
                            job.append(label, 0.0, plain);
                        }
                        let row = ui.add_sized(
                            [ui.available_width(), HEIGHT],
                            egui::Button::new(job)
                                .selected(selected)
                                .frame_when_inactive(selected)
                                .truncate(),
                        );
                        if row.clicked() {
                            picked = Some(index);
                        }
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                ui.weak(format!("{} {} {count}", cursor + 1, tr("из", "of")));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.weak(tr(
                        "↑ ↓ Выбор   Enter Подтвердить   Esc Закрыть",
                        "↑ ↓ Select   Enter Confirm   Esc Close",
                    ));
                });
            });
            chosen = picked.map(|index| entries.swap_remove(index).1);
        });
        if chosen.is_some() || response.should_close() {
            self.desktop.entries = None;
            self.desktop.palette = false;
            self.desktop.find = false;
        }
        match chosen {
            Some(Action::Run(command)) => self.apply(command),
            Some(Action::Git) => self.toggle_git(ctx),
            Some(Action::Files) => {
                self.files.open = !self.files.open;
                self.git_view.open = false;
            }
            Some(Action::Terminal) => self.terminal.open = !self.terminal.open,
            Some(Action::Sidebar) => self.sidebar = !self.sidebar,
            Some(Action::History) => {
                self.sidebar = true;
                self.history_open = true;
            }
            Some(Action::Search) => self.focus_sidebar_search(),
            Some(Action::Find) => self.desktop.open(true),
            Some(Action::Jump(id, index)) => self.transcript_layout.jump = Some((id, index)),
            None => {}
        }
    }
}

fn glyph_for_drop(painter: &egui::Painter, center: egui::Pos2) {
    paint_glyph(
        painter,
        Icon::Attach,
        center - vec2(0.0, 26.0),
        32.0,
        mint(),
    );
    painter.text(
        center + vec2(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        tr(
            "Отпустите, чтобы прикрепить к сообщению",
            "Drop to attach to your message",
        ),
        egui::FontId::proportional(17.0),
        text_color(),
    );
}

fn resize_edges(ctx: &Context) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let rect = ctx.content_rect();
    let Some(p) = ctx.pointer_hover_pos() else {
        return;
    };
    let left = p.x < rect.left() + 5.0;
    let right = p.x > rect.right() - 5.0;
    let top = p.y < rect.top() + 5.0;
    let bottom = p.y > rect.bottom() - 5.0;
    let (direction, cursor) = match (left, right, top, bottom) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, C::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, C::ResizeNeSw),
        (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
        (true, _, _, _) => (D::West, C::ResizeHorizontal),
        (_, true, _, _) => (D::East, C::ResizeHorizontal),
        (_, _, true, _) => (D::North, C::ResizeVertical),
        (_, _, _, true) => (D::South, C::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(Window::BeginResize(direction));
    }
}
