use super::{
    chrome::{
        Icon, active, base_color, glyph, icon, icon_toggle, mint, popup_open, quiet_color,
        red_color, semibold, side_color, text_color, warning_color, well_color,
    },
    menu::{self, Placement},
};
use crate::{
    git::{self, Change, ChangeKey, Group, Patch, Repository, Review},
    locale::tr,
};
use eframe::egui::{
    self, Align, Color32, Context, FontId, Frame, Key, Label, Layout, Margin, Modifiers, Rect,
    Response, RichText, ScrollArea, Sense, TextFormat, Ui, WidgetInfo, WidgetType, pos2,
    text::LayoutJob, vec2,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
const TOOL_SIZE: f32 = 30.0;

#[derive(Clone, Copy)]
struct GitColors {
    added: Color32,
    modified: Color32,
}

impl GitColors {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                added: Color32::from_rgb(146, 224, 172),
                modified: Color32::from_rgb(158, 194, 242),
            }
        } else {
            Self {
                added: Color32::from_rgb(16, 98, 61),
                modified: Color32::from_rgb(31, 85, 144),
            }
        }
    }
}

type Snapshot = Result<Option<Repository>, String>;

struct Job {
    folder: PathBuf,
    selection: Option<ChangeKey>,
    receive: Receiver<Snapshot>,
}

#[derive(Default)]
pub(super) struct GitView {
    confirmation: Option<(ChangeKey, String)>,
    reviewing: Option<Receiver<Result<(), String>>>,
    notice: Option<Result<(), String>>,
    pub open: bool,
    folder: Option<PathBuf>,
    selection: Option<ChangeKey>,
    collapsed: HashSet<Group>,
    file_open: bool,
    restore_focus: bool,
    show_headers: bool,
    snapshot: Option<Snapshot>,
    job: Option<Job>,
    refresh_at: Option<Instant>,
}

impl GitView {
    pub fn confirming(&self) -> bool {
        self.open && self.confirmation.is_some()
    }

    pub fn refresh(&mut self) {
        self.refresh_at = None;
    }

    pub fn update(&mut self, ctx: &Context, folder: Option<&Path>) {
        if self.folder.as_deref() != folder {
            self.confirmation = None;
            self.notice = None;
            self.reviewing = None;
            self.folder = folder.map(Path::to_path_buf);
            self.selection = None;
            self.collapsed.clear();
            self.file_open = false;
            self.restore_focus = false;
            self.snapshot = None;
            self.refresh();
        }
        if let Some(receiver) = &self.reviewing {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    Err(tr("Операция прервана", "Operation interrupted").into())
                }
            };
            self.notice = Some(result);
            self.reviewing = None;
            self.snapshot = None;
            self.refresh();
        }
        if let Some(job) = &self.job {
            let result = match job.receive.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => Some(Err(tr(
                    "Чтение репозитория Git прервано.",
                    "Reading the Git repository was interrupted.",
                )
                .into())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                if folder == Some(job.folder.as_path()) && self.selection == job.selection {
                    let preview = result
                        .as_ref()
                        .ok()
                        .and_then(Option::as_ref)
                        .and_then(|repo| repo.preview.as_ref());
                    if let Some((key, shown)) = &self.confirmation
                        && !matches!(preview, Some((current, Ok(patch))) if key == current && *shown == patch.text && !patch.truncated)
                    {
                        self.confirmation = None;
                        self.restore_focus = true;
                        self.notice = Some(Err(git::stale_review().into()));
                    }
                    self.selection = preview.map(|(key, _)| key.clone());
                    if self.selection != job.selection {
                        self.file_open = false;
                        self.restore_focus = false;
                    }
                    self.snapshot = Some(result);
                }
                self.job = None;
            }
        }
        let Some(folder) = folder else { return };
        if self.job.is_some() {
            return;
        }
        if let Some(delay) = self
            .refresh_at
            .and_then(|at| at.checked_duration_since(Instant::now()))
        {
            ctx.request_repaint_after(delay);
            return;
        }
        self.refresh_at = Some(Instant::now() + REFRESH_INTERVAL);
        let (send, receive) = mpsc::channel();
        let path = folder.to_owned();
        let selected = self.selection.clone();
        let repaint = ctx.clone();
        match thread::Builder::new().spawn(move || {
            let _ = send.send(git::inspect(&path, selected.as_ref()));
            repaint.request_repaint();
        }) {
            Ok(_) => {
                self.job = Some(Job {
                    folder: folder.to_owned(),
                    selection: self.selection.clone(),
                    receive,
                })
            }
            Err(error) => {
                self.confirmation = None;
                self.snapshot = Some(Err(format!(
                    "{} {error}",
                    tr(
                        "Не удалось начать чтение Git.",
                        "Could not start reading Git."
                    ),
                )));
                ctx.request_repaint_after(REFRESH_INTERVAL);
            }
        }
    }

    pub fn dock(&mut self, ctx: &Context) {
        let available = ctx.available_rect();
        let frame = Frame::new()
            .fill(side_color())
            .inner_margin(Margin::symmetric(10, 8));
        if available.width() >= 640.0 {
            let max = (available.width() - 380.0).min(640.0);
            egui::SidePanel::right("git-dock")
                .default_width((available.width() * 0.46).min(440.0))
                .width_range(260.0..=max)
                .frame(frame)
                .show(ctx, |ui| self.panel(ui, false));
        } else {
            egui::TopBottomPanel::bottom("git-dock-compact")
                .exact_height((available.height() * 0.48).min(360.0))
                .frame(frame)
                .show(ctx, |ui| self.panel(ui, true));
        }
    }

    fn header(&mut self, ui: &mut Ui, detail_only: bool) {
        ui.horizontal(|ui| {
            if detail_only {
                let back = icon(
                    ui,
                    Icon::Back,
                    tr("К списку файлов", "Back to files"),
                    TOOL_SIZE,
                );
                if std::mem::take(&mut self.restore_focus) {
                    back.request_focus();
                }
                if back.clicked() {
                    self.file_open = false;
                    self.restore_focus = true;
                    ui.ctx().request_repaint();
                }
            } else {
                ui.add_space(4.0);
                ui.label(semibold(tr("Git", "Git")).size(17.0).color(text_color()));
                ui.add_space(4.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon(
                    ui,
                    Icon::Close,
                    tr("Закрыть Git (Ctrl+Shift+G)", "Close Git (Ctrl+Shift+G)"),
                    TOOL_SIZE,
                )
                .clicked()
                {
                    self.open = false;
                    ui.ctx().request_repaint();
                }
                if detail_only && let Some(key) = &self.selection {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        file_title(ui, key);
                    });
                    return;
                }
                let enabled = self.folder.is_some() && self.reviewing.is_none();
                let refresh = ui.add_enabled_ui(enabled, |ui| {
                    icon(
                        ui,
                        Icon::Refresh,
                        tr("Обновить Git", "Refresh Git"),
                        TOOL_SIZE,
                    )
                });
                if refresh.inner.clicked() {
                    self.refresh();
                    ui.ctx().request_repaint();
                }
                if let Some(Ok(Some(repo))) = &self.snapshot {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let branch = repo
                            .branch
                            .as_deref()
                            .unwrap_or_else(|| tr("Отсоединённый HEAD", "Detached HEAD"));
                        mark(ui, Icon::Branches, quiet_color());
                        ui.add(
                            Label::new(RichText::new(branch).monospace().color(quiet_color()))
                                .truncate()
                                .show_tooltip_when_elided(false),
                        )
                        .on_hover_text(format!("{branch}\n{}", repo.root.display()));
                    });
                }
            });
        });
        ui.add(egui::Separator::default().spacing(4.0));
    }

    fn panel(&mut self, ui: &mut Ui, compact: bool) {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.spacing_mut().interact_size.y = TOOL_SIZE;
        let colors = GitColors::new(ui.visuals().dark_mode);
        let single_pane = compact && ui.available_width() < 340.0;
        let detail_only = single_pane && self.file_open && self.selection.is_some();
        self.header(ui, detail_only);

        if let Some(result) = &self.notice {
            let dismissed = ui
                .horizontal(|ui| {
                    let (kind, color, message) = match result {
                        Ok(()) => (
                            Icon::Check,
                            colors.added,
                            tr("Изменения применены", "Changes applied"),
                        ),
                        Err(error) => (Icon::Alert, red_color(), error.as_str()),
                    };
                    mark(ui, kind, color);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close = icon(
                            ui,
                            Icon::Close,
                            tr("Скрыть сообщение", "Dismiss message"),
                            24.0,
                        );
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                Label::new(RichText::new(message).size(13.0).color(color))
                                    .truncate(),
                            );
                        });
                        close.clicked()
                    })
                    .inner
                })
                .inner;
            if dismissed {
                self.notice = None;
            }
        }

        let repo = match &self.snapshot {
            _ if self.folder.is_none() => {
                state(
                    ui,
                    Icon::Folder,
                    quiet_color(),
                    tr("Проект не открыт", "No project open"),
                    tr(
                        "Откройте папку проекта (Ctrl+O).",
                        "Open a project folder (Ctrl+O).",
                    ),
                );
                return;
            }
            None => {
                loading(ui, tr("Читаем репозиторий…", "Reading repository…"));
                return;
            }
            Some(Ok(None)) => {
                state(
                    ui,
                    Icon::Branches,
                    quiet_color(),
                    tr("Нет репозитория Git", "No Git repository"),
                    tr(
                        "Откройте папку с репозиторием (Ctrl+O).",
                        "Open a folder in a repository (Ctrl+O).",
                    ),
                );
                return;
            }
            Some(Err(error)) => {
                state(
                    ui,
                    Icon::Alert,
                    red_color(),
                    tr("Ошибка Git", "Git error"),
                    error,
                );
                return;
            }
            Some(Ok(Some(repo))) => repo,
        };
        let Some(change) = repo
            .changes
            .iter()
            .find(|c| Some(&c.key) == self.selection.as_ref())
            .or_else(|| repo.changes.first())
        else {
            state(
                ui,
                Icon::Check,
                colors.added,
                tr("Нет локальных изменений", "No local changes"),
                tr(
                    "Изменённые файлы появятся здесь.",
                    "Edited files will appear here.",
                ),
            );
            return;
        };
        let key = &change.key;
        let mut file = FileReview::new(repo, change, self.reviewing.is_some());
        let mut list = |ui: &mut Ui, height| {
            changes(
                ui,
                repo,
                &mut file,
                &mut self.collapsed,
                height,
                colors,
                std::mem::take(&mut self.restore_focus),
            )
        };
        let picked = if detail_only {
            None
        } else if compact && !single_pane {
            egui::SidePanel::left("git-files-compact")
                .exact_width((ui.available_width() * 0.40).min(220.0))
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(Margin {
                    right: 8,
                    ..Margin::ZERO
                }))
                .show_inside(ui, |ui| list(ui, ui.available_height()))
                .inner
        } else {
            let height = ui.available_height() * if single_pane { 1.0 } else { 0.44 };
            list(ui, height)
        };
        if !single_pane || detail_only {
            file.preview(ui, &repo.root, detail_only, &mut self.show_headers, colors);
        }
        if let Some((picked, open)) = picked {
            self.file_open = single_pane && open;
            self.restore_focus = self.file_open;
            if &picked != key {
                self.confirmation = None;
                self.notice = None;
                self.selection = Some(picked);
                self.refresh();
            }
            ui.ctx().request_repaint();
            return;
        }

        let Some(Ok(patch)) = file.patch else { return };
        if file.blocker.is_some() {
            return;
        }
        let opening = file.action == Some(Review::Discard);
        if opening {
            self.confirmation = Some((key.clone(), patch.text.clone()));
            file.action = None;
        }
        if self.confirmation.is_some()
            && let Some(confirmed) = confirm_discard(ui, key, opening)
        {
            self.confirmation = None;
            if confirmed {
                file.action = Some(Review::Discard);
            } else {
                // egui keeps the modal layer active until the next pass.
                self.restore_focus = true;
                ui.ctx().request_repaint();
            }
        }
        if let Some(action) = file.action {
            let (send, receiver) = mpsc::channel();
            self.notice = None;
            self.job = None;
            let (root, key, text, ctx) = (
                repo.root.clone(),
                key.clone(),
                patch.text.clone(),
                ui.ctx().clone(),
            );
            match thread::Builder::new().spawn(move || {
                let _ = send.send(git::review(&root, &key, &text, action));
                ctx.request_repaint();
            }) {
                Ok(_) => self.reviewing = Some(receiver),
                Err(error) => {
                    self.notice = Some(Err(format!(
                        "{} {error}",
                        tr(
                            "Не удалось запустить операцию Git.",
                            "Could not start the Git operation."
                        )
                    )))
                }
            }
            ui.ctx().request_repaint();
        }
    }
}

#[derive(Clone, Copy)]
enum Row<'a> {
    Heading(Group, usize),
    File(&'a Change),
}

fn navigate_files<'a>(
    ui: &Ui,
    list: egui::Id,
    rows: &[Row<'a>],
    index: usize,
    response: &Response,
) -> Option<&'a ChangeKey> {
    if !response.has_focus() || egui::Popup::is_any_open(ui.ctx()) {
        return None;
    }
    let down = ui.input_mut(|i| {
        if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            Some(true)
        } else {
            i.consume_key(Modifiers::NONE, Key::ArrowUp)
                .then_some(false)
        }
    })?;
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    let file_at = |n: usize| match rows[n] {
        Row::Heading(..) => None,
        Row::File(change) => Some((n, &change.key)),
    };
    let (next, key) = if down {
        (index + 1..rows.len()).find_map(file_at)
    } else {
        (0..index).rev().find_map(file_at)
    }?;
    ui.memory_mut(|m| m.request_focus(list.with(key)));
    // The next row may be outside the visible range rendered by show_rows.
    let dy = (next as f32 - index as f32) * (response.rect.height() + ui.spacing().item_spacing.y);
    ui.scroll_to_rect(response.rect.translate(vec2(0.0, dy)), None);
    Some(key)
}

fn changes(
    ui: &mut Ui,
    repo: &Repository,
    file: &mut FileReview<'_>,
    collapsed: &mut HashSet<Group>,
    max_height: f32,
    colors: GitColors,
    restore_focus: bool,
) -> Option<(ChangeKey, bool)> {
    let mut rows = Vec::with_capacity(repo.changes.len() + 4);
    for group in repo.changes.chunk_by(|a, b| a.key.group == b.key.group) {
        let kind = group[0].key.group;
        rows.push(Row::Heading(kind, group.len()));
        if !collapsed.contains(&kind) {
            rows.extend(group.iter().map(Row::File));
        }
    }
    let id = egui::Id::new(("git-files", &repo.root));
    let height = if ui.available_width() < 220.0 {
        TOOL_SIZE
    } else {
        menu::ROW_HEIGHT
    };
    let mut picked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ScrollArea::vertical()
            .id_salt(id)
            .animated(false)
            .min_scrolled_height(1.0)
            .max_height(max_height)
            .auto_shrink([false, true])
            .show_rows(ui, height, rows.len(), |ui, range| {
                for index in range {
                    let row = rows[index];
                    let (row_id, selected) = match row {
                        Row::Heading(kind, _) => (id.with(kind), false),
                        Row::File(change) => (id.with(&change.key), change.key == file.change.key),
                    };
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
                    let response = ui.interact(rect, row_id, Sense::click());
                    if selected && restore_focus {
                        response.request_focus();
                    }
                    if response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                    draw_row(ui, &response, row, selected, collapsed, colors);

                    let Row::File(change) = row else { continue };
                    let open = response.clicked();
                    if open {
                        response.request_focus();
                    }
                    if open || response.secondary_clicked() || menu::context_key(&response) {
                        picked = Some((change.key.clone(), open));
                    } else if let Some(target) = navigate_files(ui, id, &rows, index, &response) {
                        picked = Some((target.clone(), false));
                    }
                    menu::show(&response, Placement::Context, 244.0, |menu| {
                        file.menu(menu, change);
                    });
                }
            });
    });
    picked
}

fn draw_row(
    ui: &Ui,
    response: &Response,
    row: Row<'_>,
    selected: bool,
    collapsed: &mut HashSet<Group>,
    colors: GitColors,
) {
    let rect = response.rect;
    let small = rect.width() < 184.0;
    let pressed = response.is_pointer_button_down_on();
    let secondary = |ink: Color32| {
        if selected || pressed {
            ink.lerp_to_gamma(text_color(), 0.30)
        } else {
            ink
        }
    };
    let (leading, title, suffix, color) = match row {
        Row::Heading(group, count) => {
            let closed = collapsed.contains(&group);
            let name = group_name(group);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::CollapsingHeader,
                    ui.is_enabled(),
                    !closed,
                    format!("{name} ({count})"),
                )
            });
            if response.clicked() {
                if closed {
                    collapsed.remove(&group);
                } else {
                    collapsed.insert(group);
                }
                ui.ctx().request_repaint();
            }
            let label = match (small, group) {
                (true, Group::Staged) => tr("В индексе", "Staged"),
                (true, Group::Working) => tr("Вне индекса", "Unstaged"),
                (true, Group::Untracked) => tr("Новые файлы", "Untracked"),
                _ => name,
            };
            let color = secondary(if group == Group::Conflict {
                warning_color()
            } else {
                quiet_color()
            });
            (
                Some(if closed { Icon::Right } else { Icon::Down }),
                egui::WidgetText::from(semibold(label).size(12.5).color(color)),
                count.to_string(),
                color,
            )
        }
        Row::File(change) => {
            let (color, status) = change_status(change.status, colors);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    selected,
                    format!("{status}: {}", change_path(change)),
                )
            });
            response
                .clone()
                .on_hover_text(format!("{status}\n{}", change_path(change)));
            let (parent, name) = file_parts(&change.key.path);
            let mut label = LayoutJob::default();
            let font = if selected {
                egui::TextStyle::Button.resolve(ui.style())
            } else {
                FontId::proportional(13.5)
            };
            label.append(name, 0.0, TextFormat::simple(font, text_color()));
            if !parent.is_empty() {
                label.append(
                    parent,
                    8.0,
                    TextFormat::simple(FontId::proportional(12.0), secondary(quiet_color())),
                );
            }
            (
                (!small).then_some(Icon::File),
                label.into(),
                change.status.to_string(),
                secondary(color),
            )
        }
    };
    if selected {
        ui.painter().rect_filled(rect, 7, active());
    } else if response.hovered() || response.has_focus() || pressed || popup_open(response) {
        let fill = side_color().lerp_to_gamma(text_color(), if pressed { 0.14 } else { 0.07 });
        ui.painter().rect_filled(rect, 7, fill);
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 7, (1.0, mint()), egui::StrokeKind::Inside);
    }
    let y = rect.center().y;
    let mut left = rect.left() + 8.0;
    if let Some(kind) = leading {
        glyph(
            ui,
            kind,
            pos2(left + 8.0, y),
            16.0,
            if selected { mint() } else { quiet_color() },
        );
        left += 23.0;
    }
    let status = ui.painter().text(
        pos2(rect.right() - 10.0, y),
        egui::Align2::RIGHT_CENTER,
        suffix,
        FontId::monospace(13.0),
        color,
    );
    let title = title.into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (status.left() - left - 8.0).max(1.0),
        egui::TextStyle::Button,
    );
    ui.painter()
        .galley(pos2(left, y - title.size().y / 2.0), title, text_color());
}

struct FileReview<'a> {
    change: &'a Change,
    patch: Option<&'a Result<Patch, String>>,
    blocker: Option<&'static str>,
    busy: bool,
    action: Option<Review>,
}

impl<'a> FileReview<'a> {
    fn new(repo: &'a Repository, change: &'a Change, busy: bool) -> Self {
        let patch = repo
            .preview
            .as_ref()
            .filter(|(key, _)| *key == change.key)
            .map(|(_, result)| result);
        let blocker = match patch {
            _ if busy => Some(tr("Идёт операция Git…", "Git operation in progress…")),
            None => Some(tr("Загружаем diff…", "Loading diff…")),
            Some(Err(_)) => Some(tr("Не удалось прочитать diff.", "Could not read the diff.")),
            Some(Ok(patch)) => patch.review_blocker(change.key.group),
        };
        Self {
            change,
            patch,
            blocker,
            busy,
            action: None,
        }
    }

    fn menu(&mut self, menu: &mut menu::Menu<'_>, change: &Change) {
        let key = &change.key;
        menu.heading(file_parts(&key.path).1);
        let reason = if *key == self.change.key {
            self.blocker
        } else {
            Some(tr("Загружаем diff…", "Loading diff…"))
        };
        let mut item = |menu: &mut menu::Menu<'_>, action| {
            let (kind, label) = action_info(action);
            let response = menu.add_enabled(reason.is_none(), menu::action(kind, label));
            if let Some(reason) = reason {
                response.on_disabled_hover_text(reason);
            } else if response.clicked() {
                self.action = Some(action);
            }
        };
        item(menu, index_action(key.group));
        if menu
            .add(menu::action(Icon::Copy, tr("Копировать путь", "Copy path")))
            .clicked()
        {
            menu.ui.ctx().copy_text(key.path.clone());
        }
        if key.group == Group::Working {
            menu.separator();
            item(menu, Review::Discard);
        }
    }

    fn controls(&mut self, ui: &mut Ui, icons_only: bool) {
        let group = self.change.key.group;
        let action = index_action(group);
        if action_button(ui, action, icons_only, self.blocker).clicked() {
            self.action = Some(action);
        }
        if group == Group::Working {
            let short = icons_only || ui.available_width() < 132.0;
            if ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    action_button(ui, Review::Discard, short, self.blocker)
                })
                .inner
                .clicked()
            {
                self.action = Some(Review::Discard);
            }
        }
    }

    fn preview(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        detail_only: bool,
        show_headers: &mut bool,
        colors: GitColors,
    ) {
        let key = &self.change.key;
        let patch = self.patch.and_then(|p| p.as_ref().ok());
        let hunks = patch.and_then(|p| diff_hunks(&p.text));
        let diff = patch.map(|p| {
            let text = if *show_headers {
                &p.text
            } else {
                hunks.unwrap_or(&p.text)
            };
            highlight(text, colors)
        });
        let tight = detail_only || ui.available_height() < 120.0;
        let roomy = ui.available_height() >= 200.0;
        if roomy && !detail_only {
            ui.add(egui::Separator::default().spacing(8.0));
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(patch) = patch.filter(|p| !p.text.is_empty()) {
                    patch_tools(ui, patch, hunks.is_some(), show_headers);
                }
                if tight {
                    let width = if detail_only {
                        ui.available_width()
                    } else if key.group == Group::Working {
                        2.0 * TOOL_SIZE + ui.spacing().item_spacing.x
                    } else {
                        TOOL_SIZE
                    };
                    ui.allocate_ui_with_layout(
                        vec2(width, TOOL_SIZE),
                        Layout::left_to_right(Align::Center),
                        |ui| self.controls(ui, true),
                    );
                    if detail_only {
                        return;
                    }
                } else if let Some(diff) = &diff
                    && !patch.is_some_and(|p| p.truncated)
                    && ui.available_width() > 120.0
                {
                    if diff.removed > 0 {
                        ui.label(
                            RichText::new(format!("−{}", diff.removed))
                                .monospace()
                                .color(red_color()),
                        )
                        .on_hover_text(tr("Удалено строк", "Lines removed"));
                    }
                    if diff.added > 0 {
                        ui.label(
                            RichText::new(format!("+{}", diff.added))
                                .monospace()
                                .color(colors.added),
                        )
                        .on_hover_text(tr("Добавлено строк", "Lines added"));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    file_title(ui, key)
                });
            });
        });
        if roomy && !detail_only {
            let (parent, _) = file_parts(&key.path);
            let group = group_name(key.group);
            let detail = if parent.is_empty() {
                group.to_owned()
            } else {
                format!("{group} · {parent}")
            };
            ui.add(
                Label::new(RichText::new(detail).small().color(quiet_color()))
                    .truncate()
                    .show_tooltip_when_elided(false),
            )
            .on_hover_text(change_path(self.change));
            ui.add_space(3.0);
        }
        let footer = if tight { 0.0 } else { TOOL_SIZE + 8.0 };
        let height = (ui.available_height() - footer - 12.0).max(1.0);
        Frame::new()
            .fill(base_color())
            .corner_radius(10)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(height);
                ScrollArea::both()
                    .id_salt(("git-diff", root, key, *show_headers))
                    .min_scrolled_height(1.0)
                    .min_scrolled_width(1.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.patch {
                        None => loading(ui, tr("Загружаем diff…", "Loading diff…")),
                        Some(Err(error)) => {
                            ui.add(Label::new(RichText::new(error).color(red_color())).wrap());
                        }
                        Some(Ok(_)) => {
                            if let Some(reason) = self.blocker.filter(|_| !self.busy) {
                                ui.add(
                                    Label::new(
                                        RichText::new(reason).small().color(warning_color()),
                                    )
                                    .wrap(),
                                );
                            }
                            if let Some(diff) = diff {
                                paint_diff(ui, diff.job);
                            }
                        }
                    });
            });
        if !tight {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.busy {
                    loading(ui, tr("Применяем изменения…", "Applying changes…"));
                } else {
                    self.controls(ui, ui.available_width() < 178.0);
                }
            });
        }
    }
}

fn patch_tools(ui: &mut Ui, patch: &Patch, has_header: bool, show_headers: &mut bool) {
    let copy = if patch.truncated {
        tr("Копировать фрагмент diff", "Copy partial diff")
    } else {
        tr("Копировать весь diff", "Copy full diff")
    };
    if icon(ui, Icon::Copy, copy, TOOL_SIZE).clicked() {
        ui.ctx().copy_text(patch.text.clone());
    }
    if has_header {
        let label = if *show_headers {
            tr("Скрыть заголовок diff", "Hide diff header")
        } else {
            tr("Показать заголовок diff", "Show diff header")
        };
        if icon_toggle(ui, Icon::Lines, label, TOOL_SIZE, *show_headers).clicked() {
            *show_headers = !*show_headers;
            ui.ctx().request_repaint();
        }
    }
}

fn index_action(group: Group) -> Review {
    if group == Group::Staged {
        Review::Unstage
    } else {
        Review::Stage
    }
}

fn action_info(action: Review) -> (Icon, &'static str) {
    match action {
        Review::Stage => (Icon::Add, tr("В индекс", "Stage")),
        Review::Unstage => (Icon::Minus, tr("Убрать из индекса", "Unstage")),
        Review::Discard => (Icon::Trash, tr("Отклонить…", "Discard…")),
    }
}

fn action_button(ui: &mut Ui, action: Review, short: bool, reason: Option<&str>) -> Response {
    let (kind, label) = action_info(action);
    let danger = action == Review::Discard;
    let color = if danger { red_color() } else { text_color() };
    let response = ui
        .add_enabled_ui(reason.is_none(), |ui| {
            ui.spacing_mut().button_padding = vec2(if short { 7.0 } else { 10.0 }, 4.0);
            if danger {
                let hover = &mut ui.visuals_mut().widgets.hovered;
                hover.weak_bg_fill = side_color().lerp_to_gamma(red_color(), 0.09);
                hover.bg_stroke = egui::Stroke::NONE;
            }
            let symbol = egui::Atom::custom(ui.id().with("git-action"), vec2(16.0, 16.0));
            let button = if short {
                egui::Button::new(symbol)
            } else {
                egui::Button::new((symbol, RichText::new(label).color(color)))
            };
            let output = button
                .frame_when_inactive(!danger)
                .min_size(vec2(TOOL_SIZE, TOOL_SIZE))
                .atom_ui(ui);
            for (_, rect) in output.custom_rects() {
                glyph(
                    ui,
                    kind,
                    rect.center(),
                    16.0,
                    if danger { color } else { mint() },
                );
            }
            output
                .response
                .widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
            output.response
        })
        .inner;
    if let Some(reason) = reason {
        response.on_disabled_hover_text(reason)
    } else {
        response.on_hover_text(label)
    }
}

fn confirm_discard(ui: &Ui, key: &ChangeKey, opening: bool) -> Option<bool> {
    let dialog = egui::Modal::new("discard-diff".into())
        .frame(Frame::window(ui.style()).fill(well_color()))
        .show(ui.ctx(), |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 72.0).clamp(220.0, 360.0));
            ui.horizontal(|ui| {
                mark(ui, Icon::Alert, red_color());
                ui.label(
                    semibold(tr("Отклонить изменения?", "Discard changes?"))
                        .size(17.0)
                        .color(text_color()),
                );
            });
            ScrollArea::vertical()
                .max_height(ui.ctx().content_rect().height() * 0.25)
                .show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new(&key.path).monospace().color(text_color())).wrap(),
                    );
                });
            ui.label(
                RichText::new(tr(
                    "Изменения вне индекса будут потеряны. Это действие нельзя отменить.",
                    "Unstaged changes will be lost. This cannot be undone.",
                ))
                .size(13.5)
                .color(quiet_color()),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let cancel = ui.button(tr("Отмена", "Cancel"));
                if opening {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    ui.close();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.button(semibold(tr("Отклонить", "Discard")).color(red_color()))
                        .clicked()
                })
                .inner
            })
            .inner
        });
    if dialog.should_close() {
        Some(false)
    } else {
        dialog.inner.then_some(true)
    }
}

fn file_title(ui: &mut Ui, key: &ChangeKey) {
    let (_, name) = file_parts(&key.path);
    ui.add(
        Label::new(semibold(name).size(14.0).color(text_color()))
            .truncate()
            .show_tooltip_when_elided(false),
    )
    .on_hover_text(&key.path);
}

fn file_parts(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn change_path(change: &Change) -> String {
    match &change.original {
        Some(original) => format!("{original} → {}", change.key.path),
        None => change.key.path.clone(),
    }
}

fn change_status(status: char, colors: GitColors) -> (Color32, &'static str) {
    match status {
        'A' => (colors.added, tr("Добавлен", "Added")),
        'M' => (colors.modified, tr("Изменён", "Modified")),
        'D' => (red_color(), tr("Удалён", "Deleted")),
        'R' => (colors.modified, tr("Переименован", "Renamed")),
        'C' => (colors.added, tr("Скопирован", "Copied")),
        'T' => (
            colors.modified,
            tr("Изменён тип файла", "File type changed"),
        ),
        'U' => (warning_color(), tr("Конфликт", "Conflict")),
        '?' => (quiet_color(), tr("Не отслеживается", "Untracked")),
        _ => (quiet_color(), tr("Изменение", "Change")),
    }
}

fn group_name(group: Group) -> &'static str {
    match group {
        Group::Staged => tr("Подготовленные", "Staged"),
        Group::Working => tr("Рабочие изменения", "Working tree"),
        Group::Untracked => tr("Неотслеживаемые", "Untracked"),
        Group::Conflict => tr("Конфликты", "Conflicts"),
    }
}

fn mark(ui: &mut Ui, kind: Icon, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
    glyph(ui, kind, rect.center(), 16.0, color);
}

fn state(ui: &mut Ui, kind: Icon, color: Color32, title: &str, detail: &str) {
    ScrollArea::vertical()
        .min_scrolled_height(1.0)
        .show(ui, |ui| {
            Frame::new().inner_margin(8).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    mark(ui, kind, color);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(semibold(title).size(14.0).color(text_color()));
                        ui.add(
                            Label::new(RichText::new(detail).size(13.0).color(quiet_color()))
                                .wrap(),
                        );
                    });
                });
            });
        });
}

fn loading(ui: &mut Ui, message: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(16.0).color(quiet_color()));
        ui.add(Label::new(RichText::new(message).size(13.0).color(quiet_color())).truncate());
    });
}

fn diff_hunks(text: &str) -> Option<&str> {
    if !text.starts_with("diff ") || text.contains("\ndiff ") {
        return None;
    }
    let start = text.find("\n@@")?;
    let header = &text[..start];
    if header.contains("\nold mode ")
        || header.contains("\nrename from ")
        || header.contains("\ncopy from ")
    {
        return None;
    }
    Some(&text[start + 1..])
}

#[derive(Default)]
struct Diff {
    job: LayoutJob,
    added: usize,
    removed: usize,
}

fn highlight(text: &str, colors: GitColors) -> Diff {
    let mut diff = Diff::default();
    let tint = |ink| base_color().lerp_to_gamma(ink, 0.12);
    let mut prefix_width = 0;
    for line in text.split_inclusive('\n') {
        let (color, background) = if line.starts_with("@@") {
            prefix_width = line.bytes().take_while(|&b| b == b'@').count() - 1;
            (colors.modified, tint(colors.modified))
        } else if line.starts_with("diff ") {
            prefix_width = 0;
            (text_color(), well_color())
        } else if prefix_width == 0 || line.starts_with('\\') {
            (quiet_color(), Color32::TRANSPARENT)
        } else {
            let columns = &line.as_bytes()[..prefix_width.min(line.len())];
            if columns.contains(&b'+') {
                diff.added += 1;
                (colors.added, tint(colors.added))
            } else if columns.contains(&b'-') {
                diff.removed += 1;
                (red_color(), tint(red_color()))
            } else {
                (text_color(), Color32::TRANSPARENT)
            }
        };
        diff.job.append(
            line,
            0.0,
            TextFormat {
                font_id: FontId::monospace(13.0),
                color,
                background,
                line_height: Some(if prefix_width == 0 { 17.0 } else { 20.0 }),
                ..Default::default()
            },
        );
    }
    diff
}

fn paint_diff(ui: &mut Ui, job: LayoutJob) {
    // Unwrapped rows match the sections one-to-one. Keep one selectable label
    // so the full-width highlights don't add whitespace to the copied patch.
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let origin = ui.next_widget_position().to_vec2();
    let clip = ui.clip_rect();
    let first = galley
        .rows
        .partition_point(|row| origin.y + row.rect().bottom() < clip.top());
    for (row, section) in galley.rows.iter().zip(&galley.job.sections).skip(first) {
        if origin.y + row.pos.y > clip.bottom() {
            break;
        }
        let background = section.format.background;
        if background != Color32::TRANSPARENT {
            let rect =
                Rect::from_x_y_ranges(clip.x_range(), row.rect().translate(origin).y_range());
            ui.painter().rect_filled(rect, 0, background);
        }
    }
    ui.add(Label::new(galley).selectable(true).extend());
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2, RawInput};

    fn fixture() -> GitView {
        let key = ChangeKey {
            group: Group::Working,
            path: "src/fixture.rs".into(),
        };
        GitView {
            open: true,
            folder: Some("fixture".into()),
            selection: Some(key.clone()),
            snapshot: Some(Ok(Some(Repository {
                root: "fixture".into(),
                branch: Some("feature/a-long-branch-name".into()),
                changes: vec![Change {
                    key: key.clone(),
                    status: 'M',
                    original: None,
                }],
                preview: Some((
                    key,
                    Ok(Patch {
                        text: format!(
                            "diff --git a/src/fixture.rs b/src/fixture.rs\n@@ -1 +1 @@\n-old\n+{}",
                            "long ".repeat(120)
                        ),
                        truncated: false,
                    }),
                )),
            }))),
            ..Default::default()
        }
    }

    #[test]
    fn git_dock_preserves_the_workspace_at_wide_and_compact_sizes() {
        let mut git = fixture();
        for (window, compact) in [(vec2(1080.0, 620.0), false), (vec2(680.0, 480.0), true)] {
            let ctx = Context::default();
            super::super::chrome::fonts(&ctx);
            super::super::chrome::theme(&ctx);
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
                    ..Default::default()
                },
                |ctx| {
                    egui::SidePanel::left("test-sidebar")
                        .exact_width(288.0)
                        .show(ctx, |_| {});
                    let before = ctx.available_rect();
                    git.dock(ctx);
                    let after = ctx.available_rect();
                    assert_eq!(before.min, after.min);
                    if compact {
                        assert_eq!(before.width(), after.width());
                        assert!((240.0..before.height()).contains(&after.height()));
                    } else {
                        assert_eq!(before.height(), after.height());
                        assert!((380.0..before.width()).contains(&after.width()));
                    }
                },
            );
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(text)
                if text.galley.text().starts_with("@@ ") && s.clip_rect.contains(text.pos)))
            );
        }
    }

    #[test]
    fn opening_a_file_at_max_zoom_leaves_the_diff_visible() {
        let mut git = fixture();
        let ctx = Context::default();
        super::super::chrome::fonts(&ctx);
        super::super::chrome::theme(&ctx);
        let mut draw = |events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0) / 1.5)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::SidePanel::left("test-sidebar")
                        .exact_width(288.0)
                        .show(ctx, |_| {});
                    git.dock(ctx);
                },
            )
        };
        let list = draw(vec![]);
        let pos = list
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("fixture.rs") => {
                    Some(text.pos + vec2(8.0, 6.0))
                }
                _ => None,
            })
            .unwrap();
        for pressed in [true, false] {
            draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        let detail = draw(vec![]);
        assert!(detail.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(text)
            if text.galley.text().starts_with("@@ ") && s.clip_rect.contains(text.pos + vec2(0.0, 19.0)))));
    }

    fn focused_file(git: &GitView) -> Context {
        let ctx = Context::default();
        super::super::chrome::fonts(&ctx);
        super::super::chrome::theme(&ctx);
        let row = egui::Id::new(("git-files", git.folder.as_ref().unwrap()))
            .with(git.selection.as_ref().unwrap());
        ctx.memory_mut(|m| m.request_focus(row));
        ctx
    }

    fn frame(ctx: &Context, git: &mut GitView, key: Option<Key>) -> egui::FullOutput {
        let modifiers = if key == Some(Key::F10) {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let events = key
            .into_iter()
            .map(|key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            })
            .collect();
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860.0, 540.0))),
                events,
                modifiers,
                focused: true,
                ..Default::default()
            },
            |ctx| git.dock(ctx),
        )
    }

    #[test]
    fn navigating_past_the_viewport_and_between_groups_cannot_apply_the_previous_patch() {
        let mut git = fixture();
        let next = ChangeKey {
            group: Group::Untracked,
            path: "notes.txt".into(),
        };
        let Some(Ok(Some(repo))) = &mut git.snapshot else {
            unreachable!()
        };
        repo.changes.extend((1..=10).map(|n| Change {
            key: ChangeKey {
                group: Group::Working,
                path: format!("src/file{n}.rs"),
            },
            status: 'M',
            original: None,
        }));
        repo.changes.push(Change {
            key: next.clone(),
            status: '?',
            original: None,
        });
        let steps = repo.changes.len() - 1;
        let ctx = focused_file(&git);
        frame(&ctx, &mut git, None);
        for _ in 0..steps {
            frame(&ctx, &mut git, Some(Key::ArrowDown));
        }
        assert_eq!(git.selection.as_ref(), Some(&next));
        frame(&ctx, &mut git, Some(Key::F10));
        assert!(egui::Popup::is_any_open(&ctx));
        let output = frame(&ctx, &mut git, Some(Key::Enter));
        assert!(output.platform_output.commands.iter().any(|cmd| {
            matches!(cmd, egui::OutputCommand::CopyText(text) if text == &next.path)
        }));
        assert!(git.reviewing.is_none());
    }

    #[test]
    fn keyboard_discard_requires_confirmation_and_escape_keeps_the_patch() {
        let mut git = fixture();
        let ctx = focused_file(&git);
        frame(&ctx, &mut git, None);
        for key in [Key::F10, Key::ArrowUp, Key::Enter] {
            frame(&ctx, &mut git, Some(key));
        }
        assert!(git.confirming());
        assert!(
            git.confirmation
                .as_ref()
                .unwrap()
                .1
                .starts_with("diff --git ")
        );
        frame(&ctx, &mut git, None);
        frame(&ctx, &mut git, Some(Key::Escape));
        assert!(!git.confirming());
        assert!(git.reviewing.is_none());
        frame(&ctx, &mut git, Some(Key::F10));
        assert!(egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn auto_refresh_cancels_discard_when_the_patch_has_changed() {
        let mut git = fixture();
        let mut result = git.snapshot.take().unwrap();
        let Ok(Some(repo)) = &mut result else {
            unreachable!()
        };
        let Some((key, Ok(patch))) = &mut repo.preview else {
            unreachable!()
        };
        git.confirmation = Some((key.clone(), patch.text.clone()));
        patch.text.push_str("\n+new edit");
        let (send, receive) = mpsc::channel();
        send.send(result).unwrap();
        let folder = git.folder.clone().unwrap();
        git.job = Some(Job {
            folder: folder.clone(),
            selection: git.selection.clone(),
            receive,
        });
        git.refresh_at = Some(Instant::now() + REFRESH_INTERVAL);
        git.update(&Context::default(), Some(&folder));
        assert!(!git.confirming());
        assert!(matches!(git.notice, Some(Err(_))));
    }

    #[test]
    fn highlights_unified_and_combined_patches_without_changing_copied_text() {
        let patch = "diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -1 +1 @@\n--- removed\n+++ added\n\\ No newline at end of file\ndiff --cc file\n@@@ -1 -1 +1 @@@\n -removed from second parent\n +added to second parent\n  unchanged\n";
        let colors = GitColors::new(true);
        assert!(diff_hunks(patch).is_none());
        assert!(
            diff_hunks(
                "diff --git a/a b/a\nold mode 100644\nnew mode 100755\n@@ -1 +1 @@\n-old\n+new"
            )
            .is_none()
        );
        let Diff {
            job,
            added,
            removed,
        } = highlight(patch, colors);
        assert_eq!(job.text, patch);
        assert_eq!((added, removed), (2, 2));
        let backgrounds: Vec<_> = job
            .sections
            .iter()
            .map(|section| section.format.background)
            .collect();
        let clear = Color32::TRANSPARENT;
        let hunk = base_color().lerp_to_gamma(colors.modified, 0.12);
        let added = base_color().lerp_to_gamma(colors.added, 0.12);
        let removed = base_color().lerp_to_gamma(red_color(), 0.12);
        assert_eq!(
            backgrounds,
            [
                well_color(),
                clear,
                clear,
                hunk,
                removed,
                added,
                clear,
                well_color(),
                hunk,
                removed,
                added,
                clear,
            ]
        );
    }
}
