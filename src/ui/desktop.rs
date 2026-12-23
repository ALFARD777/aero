use super::{Aero, Command, chrome::*};
use crate::{
    locale::tr,
    model::{Item, Role},
};
use eframe::egui::{self, Align, Context, Key, Layout, Sense, ViewportCommand as Window, vec2};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Desktop {
    pub palette: bool,
    pub find: bool,
    focus: bool,
    query: String,
    cursor: usize,
    entries: Option<Vec<(String, Action)>>,
    pub(super) history_matches: std::collections::HashMap<Uuid, bool>,
    toast: Option<(String, Instant)>,
    custom: Option<bool>,
}

impl Desktop {
    pub(super) fn invalidate_search(&mut self) {
        self.entries = None;
        self.history_matches.clear();
    }

    pub fn open(&mut self, find: bool) {
        self.entries = None;
        self.find = find;
        self.palette = !find;
        self.query.clear();
        self.cursor = 0;
        self.focus = true;
    }

    pub fn toast(&mut self, text: String) {
        self.toast = Some((text, Instant::now()));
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

impl Aero {
    pub(super) fn title_bar(&mut self, ctx: &Context) {
        let custom = self.state.settings.custom_title;
        if self.desktop.custom != Some(custom) {
            ctx.send_viewport_cmd(Window::Decorations(!custom));
            self.desktop.custom = Some(custom);
        }
        if custom || !self.settings_view.open {
            egui::TopBottomPanel::top("workspace-bar")
                .exact_height(38.0)
                .frame(
                    egui::Frame::new()
                        .fill(side_color())
                        .inner_margin(egui::Margin::symmetric(10, 3)),
                )
                .show(ctx, |ui| {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    let drag =
                        ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag());
                    if custom {
                        if drag.double_clicked() {
                            ctx.send_viewport_cmd(Window::Maximized(!maximized));
                        } else if drag.drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(Window::StartDrag);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if custom {
                            if icon(ui, Icon::Close, tr("Закрыть", "Close"), 32.0).clicked()
                            {
                                ctx.send_viewport_cmd(Window::Close);
                            }
                            if icon(
                                ui,
                                if maximized {
                                    Icon::Restore
                                } else {
                                    Icon::Maximize
                                },
                                tr("Изменить размер окна", "Toggle maximize"),
                                32.0,
                            )
                            .clicked()
                            {
                                ctx.send_viewport_cmd(Window::Maximized(!maximized));
                            }
                            if icon(ui, Icon::Minus, tr("Свернуть окно", "Minimize"), 32.0)
                                .clicked()
                            {
                                ctx.send_viewport_cmd(Window::Minimized(true));
                            }
                            ui.separator();
                        }
                        if self.settings_view.open {
                            return;
                        }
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
                        let width = (ui.available_width() - 70.0).clamp(80.0, 300.0);
                        let mut center = ui.max_rect().center();
                        center.x = center.x.min(ui.cursor().right() - width / 2.0);
                        let rect = egui::Rect::from_center_size(center, vec2(width, 28.0));
                        let label = tr("Команды", "Commands");
                        if ui
                            .put(
                                rect,
                                egui::Button::new(format!("{label}     Ctrl K")).truncate(),
                            )
                            .clicked()
                        {
                            self.desktop.open(false);
                        }
                    });
                });
        }
        if custom && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            resize_edges(ctx);
        }
    }

    pub(super) fn overlays(&mut self, ctx: &Context) {
        if self.desktop.palette || self.desktop.find {
            self.command_list(ctx);
        }
        if let Some((message, start)) = &self.desktop.toast {
            let age = start.elapsed().as_secs_f32();
            if age >= 3.0 {
                self.desktop.toast = None;
            } else {
                egui::Area::new("toast".into())
                    .interactable(false)
                    .order(egui::Order::Tooltip)
                    .anchor(egui::Align2::RIGHT_BOTTOM, [-18.0, -18.0])
                    .show(ctx, |ui| {
                        ui.set_max_width(330.0);
                        if ui.style().animation_time > 0.0 {
                            ui.set_opacity((age.min(3.0 - age) / 0.16).min(1.0));
                        }
                        egui::Frame::popup(ui.style())
                            .inner_margin(12)
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(message).truncate());
                            });
                    });
                ctx.request_repaint_after(Duration::from_millis(if age < 0.16 || age > 2.8 {
                    16
                } else {
                    100
                }));
            }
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
                        format!(
                            "{} · {}",
                            self.state.group_name(project),
                            chat.display_title()
                        ),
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
            Some(Action::Search) => {
                self.sidebar = true;
                self.search_open = true;
                self.search_focus = true;
            }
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
