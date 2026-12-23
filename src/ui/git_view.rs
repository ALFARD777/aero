use super::chrome::{base_color, Icon, quiet_color, red_color, side_color, text_color, well_color, glyph, icon, semibold};
use crate::{
    git::{self, Change, ChangeKey, Group, Repository, Review},
    locale::tr,
};
use eframe::egui::{
    self, Align, Color32, Context, FontId, Frame, Label, Layout, Margin, RichText, ScrollArea,
    Sense, TextFormat, Ui, text::LayoutJob, vec2,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
const TOOL_SIZE: f32 = 30.0;
const ADDED: Color32 = Color32::from_rgb(146, 224, 172);
const HUNK: Color32 = Color32::from_rgb(158, 194, 242);
const CONFLICT: Color32 = Color32::from_rgb(243, 197, 126);
const ADDED_BG: Color32 = Color32::from_rgb(27, 55, 43);
const REMOVED_BG: Color32 = Color32::from_rgb(61, 35, 42);
const HUNK_BG: Color32 = Color32::from_rgb(35, 48, 69);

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
    snapshot: Option<Snapshot>,
    job: Option<Job>,
    refresh_at: Option<Instant>,
}

impl GitView {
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
            self.snapshot = None;
            self.refresh();
        }
        if let Some(receiver) = &self.reviewing {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(tr("Операция прервана", "Operation interrupted").into()),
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
                    self.selection = match &result {
                        Ok(Some(repo)) => repo.preview.as_ref().map(|(key, _)| key.clone()),
                        _ => None,
                    };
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
        let frame = Frame::new().fill(side_color()).inner_margin(Margin::same(10));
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

    fn panel(&mut self, ui: &mut Ui, compact: bool) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            ui.label(semibold(tr("Git", "Git")).size(17.0).color(text_color()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon(
                    ui,
                    Icon::Close,
                    tr("Закрыть панель Git", "Close Git panel"),
                    TOOL_SIZE,
                )
                .clicked()
                {
                    self.open = false;
                    ui.ctx().request_repaint();
                }
                if ui
                    .add_enabled_ui(self.folder.is_some(), |ui| {
                        icon(
                            ui,
                            Icon::Refresh,
                            tr("Обновить Git", "Refresh Git"),
                            TOOL_SIZE,
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.refresh_at = None;
                    ui.ctx().request_repaint();
                }
                if let Some(Ok(Some(repo))) = &self.snapshot {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let branch = repo
                            .branch
                            .as_deref()
                            .unwrap_or_else(|| tr("Отсоединённый HEAD", "Detached HEAD"));
                        let (mark, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
                        glyph(ui, Icon::Branches, mark.center(), 13.0, quiet_color());
                        ui.add(
                            Label::new(RichText::new(branch).monospace().color(quiet_color())).truncate(),
                        )
                        .on_hover_text(format!("{branch}\n{}", repo.root.display()));
                    });
                }
            });
        });
        ui.separator();

        let repo = match &self.snapshot {
            _ if self.folder.is_none() => {
                muted(ui, tr("Откройте папку проекта.", "Open a project folder."));
                return;
            }
            None => {
                loading(ui, tr("Читаем репозиторий…", "Reading repository…"));
                return;
            }
            Some(Ok(None)) => {
                muted(
                    ui,
                    tr(
                        "Папка не в репозитории Git.",
                        "This folder is not in a Git repository.",
                    ),
                );
                return;
            }
            Some(Err(error)) => {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.colored_label(red_color(), error);
                });
                return;
            }
            Some(Ok(Some(repo))) => repo,
        };
        if repo.changes.is_empty() {
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                glyph(ui, Icon::Check, mark.center(), 14.0, ADDED);
                muted(ui, tr("Нет локальных изменений.", "No local changes."));
            });
            return;
        }

        if let Some(result) = &self.notice {
            match result {
                Ok(()) => { ui.label(tr("Изменения применены", "Changes applied")); }
                Err(error) => { ui.colored_label(red_color(), error); }
            }
        }
        let mut action = None;
        if self.reviewing.is_some() {
            ui.spinner();
        } else if let Some((key, Ok(patch))) = &repo.preview
            && self.selection.as_ref() == Some(key)
            && !patch.truncated && patch.text.starts_with("diff --git ")
            && !patch.text.contains("\nBinary files ") && !patch.text.contains('\u{fffd}')
            && key.group != Group::Conflict
        {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                if key.group == Group::Staged {
                    if ui.button(tr("Убрать из индекса", "Unstage")).clicked() {
                        action = Some(Review::Unstage);
                    }
                } else {
                    if ui.button(tr("В индекс", "Stage")).clicked() { action = Some(Review::Stage); }
                    if key.group == Group::Working && ui.button(tr("Отклонить…", "Discard…")).clicked() {
                        self.confirmation = Some((key.clone(), patch.text.clone()));
                    }
                }
            });
            if self.confirmation.as_ref().is_some_and(|(k, text)| k == key && text == &patch.text) {
                let dialog = egui::Modal::new("discard-diff".into()).show(ui.ctx(), |ui| {
                    ui.set_max_width(350.0);
                    ui.label(semibold(tr("Отменить изменения вне индекса?", "Discard unstaged changes?")));
                    ui.label(&key.path);
                    ui.label(tr("Это действие нельзя отменить.", "This cannot be undone."));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Отмена", "Cancel")).clicked() { ui.close(); }
                        if ui.button(tr("Отклонить", "Discard")).clicked() {
                            action = Some(Review::Discard);
                            ui.close();
                        }
                    });
                });
                if dialog.should_close() { self.confirmation = None; }
            } else {
                self.confirmation = None;
            }
            if let Some(action) = action {
                let (send, receiver) = mpsc::channel();
                self.reviewing = Some(receiver);
                self.notice = None;
                self.job = None;
                let (root, key, text, ctx) = (repo.root.clone(), key.clone(), patch.text.clone(), ui.ctx().clone());
                thread::spawn(move || {
                    let _ = send.send(git::review(&root, &key, &text, action));
                    ctx.request_repaint();
                });
            }
        }
        let picked = if compact {
            let width = (ui.available_width() * 0.40).min(220.0);
            let picked = egui::SidePanel::left("git-files-compact")
                .exact_width(width)
                .resizable(false)
                .frame(Frame::new().inner_margin(Margin {
                    right: 8,
                    ..Margin::ZERO
                }))
                .show_inside(ui, |ui| {
                    changes(ui, repo, self.selection.as_ref(), ui.available_height())
                })
                .inner;
            Frame::new()
                .inner_margin(Margin {
                    left: 10,
                    ..Margin::ZERO
                })
                .show(ui, |ui| preview(ui, repo, self.selection.as_ref()));
            picked
        } else {
            let picked = changes(
                ui,
                repo,
                self.selection.as_ref(),
                ui.available_height() * 0.37,
            );
            ui.separator();
            preview(ui, repo, self.selection.as_ref());
            picked
        };
        if let Some(key) = picked {
            self.confirmation = None;
            self.notice = None;
            self.selection = Some(key);
            self.refresh();
            ui.ctx().request_repaint();
        }
    }
}

fn changes(
    ui: &mut Ui,
    repo: &Repository,
    selection: Option<&ChangeKey>,
    max_height: f32,
) -> Option<ChangeKey> {
    ScrollArea::vertical()
        .id_salt(("git-files", &repo.root))
        .max_height(max_height)
        .show(ui, |ui| {
            let mut picked = None;
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.spacing_mut().button_padding = vec2(7.0, 3.0);
            ui.spacing_mut().interact_size.y = 22.0;
            for group in [
                Group::Conflict,
                Group::Staged,
                Group::Working,
                Group::Untracked,
            ] {
                let count = repo
                    .changes
                    .iter()
                    .filter(|change| change.key.group == group)
                    .count();
                if count == 0 {
                    continue;
                }
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(count.to_string())
                                .monospace()
                                .small()
                                .color(quiet_color()),
                        );
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                Label::new(
                                    semibold(group_name(group))
                                        .small()
                                        .color(group_color(group)),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
                for change in repo
                    .changes
                    .iter()
                    .filter(|change| change.key.group == group)
                {
                    ui.push_id(&change.key, |ui| {
                        let (color, status) = change_status(change.status);
                        let (parent, name) = file_parts(&change.key.path);
                        let mut label = LayoutJob::default();
                        label.append(
                            &format!("{}  ", change.status),
                            0.0,
                            TextFormat::simple(FontId::monospace(13.0), color),
                        );
                        label.append(
                            name,
                            0.0,
                            TextFormat::simple(FontId::proportional(13.5), text_color()),
                        );
                        if !parent.is_empty() {
                            label.append(
                                parent,
                                8.0,
                                TextFormat::simple(FontId::proportional(12.0), quiet_color()),
                            );
                        }
                        let selected = selection == Some(&change.key);
                        if ui
                            .add(
                                egui::Button::new(label)
                                    .min_size(vec2(ui.available_width(), 26.0))
                                    .frame_when_inactive(selected)
                                    .selected(selected)
                                    .truncate(),
                            )
                            .on_hover_text(format!("{status}\n{}", change_path(change)))
                            .clicked()
                            && !selected
                        {
                            picked = Some(change.key.clone());
                        }
                    });
                }
            }
            picked
        })
        .inner
}

fn preview(ui: &mut Ui, repo: &Repository, selection: Option<&ChangeKey>) {
    let Some(selection) = selection else { return };
    ui.spacing_mut().item_spacing.y = 3.0;
    let (parent, name) = file_parts(&selection.path);
    let path = repo
        .changes
        .iter()
        .find(|change| change.key == *selection)
        .map_or_else(|| selection.path.clone(), change_path);
    ui.add(Label::new(semibold(name).size(14.0).color(text_color())).truncate())
        .on_hover_text(&path);
    let group = group_name(selection.group);
    let detail = if parent.is_empty() {
        group.to_owned()
    } else {
        format!("{group} · {parent}")
    };
    ui.add(Label::new(RichText::new(detail).small().color(quiet_color())).truncate())
        .on_hover_text(path);

    let patch = repo
        .preview
        .as_ref()
        .filter(|(key, _)| key == selection)
        .map(|(_, result)| result);
    match patch {
        None => loading(ui, tr("Загружаем diff…", "Loading diff…")),
        Some(Err(error)) => {
            ScrollArea::vertical().show(ui, |ui| {
                ui.colored_label(red_color(), error);
            });
        }
        Some(Ok(patch)) => {
            if patch.truncated {
                ui.label(
                    RichText::new(tr(
                        "Показано только начало большого diff.",
                        "Only the start of this large diff is shown.",
                    ))
                    .small()
                    .color(CONFLICT),
                );
            }
            if patch.text.is_empty() {
                muted(ui, tr("Нет строк для сравнения.", "No lines to compare."));
                return;
            }
            Frame::new()
                .fill(base_color())
                .corner_radius(6)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ScrollArea::both()
                        .id_salt(("git-diff", &repo.root, selection))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add(Label::new(highlight(&patch.text)).selectable(true).extend());
                        });
                });
        }
    }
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

fn group_color(group: Group) -> Color32 {
    match group {
        Group::Conflict => CONFLICT,
        Group::Staged => ADDED,
        Group::Working => HUNK,
        Group::Untracked => quiet_color(),
    }
}

fn change_status(status: char) -> (Color32, &'static str) {
    match status {
        'A' => (ADDED, tr("Добавлен", "Added")),
        'M' => (HUNK, tr("Изменён", "Modified")),
        'D' => (red_color(), tr("Удалён", "Deleted")),
        'R' => (HUNK, tr("Переименован", "Renamed")),
        'C' => (ADDED, tr("Скопирован", "Copied")),
        'T' => (HUNK, tr("Изменён тип файла", "File type changed")),
        'U' => (CONFLICT, tr("Конфликт", "Conflict")),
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

fn muted(ui: &mut Ui, message: &str) {
    ui.label(RichText::new(message).color(quiet_color()));
}

fn loading(ui: &mut Ui, message: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        muted(ui, message);
    });
}

fn highlight(text: &str) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut prefix_width = 0;
    for line in text.split_inclusive('\n') {
        let (color, background) = if line.starts_with("@@") {
            prefix_width = line.bytes().take_while(|&b| b == b'@').count() - 1;
            (HUNK, HUNK_BG)
        } else if line.starts_with("diff ") {
            prefix_width = 0;
            (text_color(), well_color())
        } else if prefix_width == 0 || line.starts_with('\\') {
            (quiet_color(), Color32::TRANSPARENT)
        } else {
            let columns = &line.as_bytes()[..prefix_width.min(line.len())];
            if columns.contains(&b'+') {
                (ADDED, ADDED_BG)
            } else if columns.contains(&b'-') {
                (red_color(), REMOVED_BG)
            } else {
                (text_color(), Color32::TRANSPARENT)
            }
        };
        job.append(
            line,
            0.0,
            TextFormat {
                font_id: FontId::monospace(13.0),
                color,
                background,
                line_height: Some(if prefix_width == 0 { 15.0 } else { 19.0 }),
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Patch;
    use egui::{Pos2, RawInput, Rect};

    #[test]
    fn git_dock_preserves_the_workspace_at_wide_and_compact_sizes() {
        let key = ChangeKey {
            group: Group::Working,
            path: "src/fixture.rs".into(),
        };
        let mut git = GitView {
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
                        text: format!("@@ -1 +1 @@\n-old\n+{}", "long ".repeat(120)),
                        truncated: false,
                    }),
                )),
            }))),
            ..Default::default()
        };
        for (window, compact) in [(vec2(1080.0, 620.0), false), (vec2(680.0, 480.0), true)] {
            let ctx = Context::default();
            super::super::chrome::fonts(&ctx);
            super::super::chrome::theme(&ctx);
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window)),
                    ..Default::default()
                },
                |ctx| {
                    egui::SidePanel::left("test-sidebar")
                        .exact_width(252.0)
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
        }
    }

    #[test]
    fn highlights_unified_and_combined_patches_without_changing_copied_text() {
        let patch = "diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -1 +1 @@\n--- removed\n+++ added\n\\ No newline at end of file\ndiff --cc file\n@@@ -1 -1 +1 @@@\n -removed from second parent\n +added to second parent\n  unchanged\n";
        let job = highlight(patch);
        assert_eq!(job.text, patch);
        let backgrounds: Vec<_> = job
            .sections
            .iter()
            .map(|section| section.format.background)
            .collect();
        let clear = Color32::TRANSPARENT;
        assert_eq!(
            backgrounds,
            [
                well_color(), clear, clear, HUNK_BG, REMOVED_BG, ADDED_BG, clear, well_color(), HUNK_BG,
                REMOVED_BG, ADDED_BG, clear,
            ]
        );
    }
}
