use super::{QUIET, RED, heading, primary, semibold, text_field};
use crate::{
    locale::tr,
    skills::{self, Download, Skill},
};
use eframe::egui::{self, Align, Layout, Ui};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub(super) struct Editor {
    library: Option<Result<Vec<Skill>, String>>,
    url: Option<String>,
    focus_url: bool,
    candidates: Option<Download>,
    work: Option<Receiver<Result<Option<Download>, String>>>,
    error: Option<String>,
    confirm: Option<String>,
}

impl Editor {
    pub(super) fn refresh(&mut self) {
        self.library = None;
        self.confirm = None;
    }

    pub(super) fn is_editing(&self) -> bool {
        self.url.is_some() || self.candidates.is_some()
    }

    fn start(
        &mut self,
        ui: &Ui,
        task: impl FnOnce() -> Result<Option<Download>, String> + Send + 'static,
    ) {
        self.error = None;
        self.confirm = None;
        let (send, receive) = mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = send.send(task());
            ctx.request_repaint();
        });
        self.work = Some(receive);
    }

    fn complete(&mut self) {
        match self.work.as_ref().map(Receiver::try_recv) {
            Some(Ok(Ok(download))) => {
                self.work = None;
                self.url = None;
                self.candidates = download;
                self.library = None;
            }
            Some(Ok(Err(error))) => {
                self.work = None;
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.work = None;
                self.error = Some(tr("Импорт прерван.", "Import interrupted.").into());
            }
            _ => {}
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, root: &Path, writable: bool) {
        self.complete();
        heading(ui, tr("Скиллы", "Skills"));
        if let Some(error) = &self.error {
            ui.colored_label(RED, error);
        }
        if self.work.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Импорт…", "Importing…"));
            });
        } else if let Some(download) = &self.candidates {
            let mut selected = None;
            ui.label(semibold(tr("Выберите скилл", "Choose a skill")));
            for (label, path) in &download.candidates {
                if ui
                    .add_enabled(writable, egui::Button::new(label).wrap())
                    .clicked()
                {
                    selected = Some(path.clone());
                }
            }
            if let Some(path) = selected {
                let root = root.to_owned();
                self.start(ui, move || {
                    skills::install(&root, &path, false)?;
                    Ok(None)
                });
            } else if ui.button(tr("Отмена", "Cancel")).clicked() {
                self.candidates = None;
                self.error = None;
            }
        } else if let Some(url) = &mut self.url {
            let hint = "https://github.com/owner/repo";
            let input = ui
                .add_enabled(
                    writable,
                    text_field(url).hint_text(hint).desired_width(f32::INFINITY),
                )
                .on_hover_text(tr("Ссылка на GitHub", "GitHub URL"));
            if std::mem::take(&mut self.focus_url) && writable {
                input.request_focus();
            }
            let mut submit =
                input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                submit |= ui
                    .add_enabled(
                        writable && !url.trim().is_empty(),
                        primary(tr("Импортировать", "Import")),
                    )
                    .clicked();
                cancel = ui.button(tr("Отмена", "Cancel")).clicked();
            });
            if cancel {
                self.url = None;
                self.error = None;
            } else if writable && submit && !url.trim().is_empty() {
                let url = url.clone();
                let root = root.to_owned();
                self.start(ui, move || {
                    let download = skills::download(&url)?;
                    if download.candidates.len() == 1 {
                        skills::install(&root, &download.candidates[0].1, false)?;
                        Ok(None)
                    } else {
                        Ok(Some(download))
                    }
                });
            }
        } else {
            let mut local = None;
            ui.add_enabled_ui(writable, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button(tr("Добавить скилл", "Add skill"), |ui| {
                        if ui.button(tr("Из GitHub", "From GitHub")).clicked() {
                            self.url = Some(String::new());
                            self.focus_url = true;
                            self.error = None;
                            ui.close();
                        }
                        if ui.button(tr("Из папки…", "From folder…")).clicked() {
                            local = rfd::FileDialog::new()
                                .pick_folder()
                                .map(|path| (path, false));
                            ui.close();
                        }
                        if ui.button(tr("Из файла…", "From file…")).clicked() {
                            local = rfd::FileDialog::new()
                                .add_filter(tr("Markdown", "Markdown"), &["md"])
                                .pick_file()
                                .map(|path| (path, true));
                            ui.close();
                        }
                    });
                });
            });
            if let Some((path, standalone)) = local {
                let root = root.to_owned();
                self.start(ui, move || {
                    skills::install(&root, &path, standalone)?;
                    Ok(None)
                });
            }
        }

        ui.add_space(8.0);
        let mut removed = false;
        match self.library.get_or_insert_with(|| {
            skills::list(root)
                .map(Option::unwrap_or_default)
                .map_err(|error| error.to_string())
        }) {
            Ok(library) => {
                for skill in library {
                    ui.separator();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.confirm.as_ref() != Some(&skill.name)
                            && ui
                                .add_enabled(
                                    writable && self.work.is_none(),
                                    egui::Button::new(tr("Удалить…", "Remove…")),
                                )
                                .clicked()
                        {
                            self.confirm = Some(skill.name.clone());
                        }
                        ui.vertical(|ui| {
                            ui.label(semibold(&skill.name));
                            if !skill.description.is_empty() {
                                ui.label(egui::RichText::new(&skill.description).color(QUIET));
                            }
                        });
                    });
                    if self.confirm.as_ref() == Some(&skill.name) {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    writable,
                                    egui::Button::new(
                                        egui::RichText::new(tr("Удалить скилл", "Remove skill"))
                                            .color(RED),
                                    ),
                                )
                                .clicked()
                            {
                                self.confirm = None;
                                match skills::remove(skill) {
                                    Ok(()) => {
                                        removed = true;
                                        self.error = None;
                                    }
                                    Err(error) => self.error = Some(error),
                                }
                            }
                            if ui.button(tr("Отмена", "Cancel")).clicked() {
                                self.confirm = None;
                            }
                        });
                    }
                }
            }
            Err(error) => {
                ui.colored_label(RED, error.as_str());
            }
        }
        if removed {
            self.library = None;
            ui.ctx().request_repaint();
        }
    }
}
