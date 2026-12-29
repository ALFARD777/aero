use super::{
    CONTROL_HEIGHT, Icon, delete_buttons, description, field, heading, icon, page_header, primary,
    red_color, section_break, section_title, semibold, text_field,
};
use crate::{
    locale::tr,
    skills::{self, Download, Skill},
    ui::menu::{self, Placement},
};
use eframe::egui::{self, Align, Layout, Ui, vec2};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub(super) struct Editor {
    library: Option<Result<Vec<Skill>, String>>,
    filter: String,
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
        self.filter.clear();
        self.confirm = None;
    }

    pub(super) fn dismiss_confirmation(&mut self) -> bool {
        self.confirm.take().is_some()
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
                self.refresh();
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
        let editing = self.is_editing();
        if editing {
            heading(ui, tr("Импорт с GitHub", "Import from GitHub"));
        } else {
            let add = page_header(ui, tr("Скиллы", "Skills"), |ui| {
                primary(
                    ui,
                    writable && self.work.is_none(),
                    tr("Добавить скилл", "Add skill"),
                )
            });
            if add.enabled() {
                self.add_menu(ui, &add, root);
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(red_color(), error);
        }
        if self.work.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if self.url.is_some() {
                    tr("Загружаем с GitHub…", "Downloading from GitHub…")
                } else {
                    tr("Импортируем скилл…", "Importing skill…")
                });
            });
        } else if editing {
            self.github(ui, root, writable);
        }
        if editing || self.work.is_some() {
            section_break(ui);
        }
        description(
            ui,
            tr(
                "Библиотека общая для всех агентов. Aero отправит список скиллов со следующим сообщением.",
                "All agents share this library. Aero sends the skill list with your next message.",
            ),
        );
        ui.add_space(8.0);
        self.installed(ui, root, writable && self.work.is_none());
    }

    fn add_menu(&mut self, ui: &Ui, add: &egui::Response, root: &Path) {
        if add.clicked() {
            self.dismiss_confirmation();
        }
        let mut local = None;
        menu::show(add, Placement::Below, 242.0, |menu| {
            if menu.add(menu::action(Icon::Folder, tr("Из папки…", "From folder…"))).clicked() {
                local = rfd::FileDialog::new()
                    .set_title(tr(
                        "Выберите папку с файлом SKILL.md",
                        "Choose a folder containing SKILL.md",
                    ))
                    .pick_folder()
                    .map(|path| (path, false));
            }
            if menu
                .add(menu::action(Icon::File, tr("Из файла SKILL.md…", "From SKILL.md file…")))
                .clicked()
            {
                local = rfd::FileDialog::new()
                    .set_title(tr("Выберите файл SKILL.md", "Choose a SKILL.md file"))
                    .add_filter(tr("Markdown", "Markdown"), &["md"])
                    .pick_file()
                    .map(|path| (path, true));
            }
            menu.separator();
            if menu.add(menu::action(Icon::Link, tr("С GitHub…", "From GitHub…"))).clicked() {
                self.url = Some(String::new());
                self.focus_url = true;
                self.error = None;
            }
        });
        if let Some((path, standalone)) = local {
            let root = root.to_owned();
            self.start(ui, move || {
                skills::install(&root, &path, standalone)?;
                Ok(None)
            });
        }
    }

    fn github(&mut self, ui: &mut Ui, root: &Path, writable: bool) {
        if let Some(download) = &self.candidates {
            let cancel = ui
                .horizontal_wrapped(|ui| {
                    section_title(ui, tr("Выберите скилл", "Choose a skill"));
                    ui.button(tr("Отмена", "Cancel")).clicked()
                })
                .inner;
            let mut selected = None;
            for (label, path) in &download.candidates {
                if ui
                    .add_enabled(writable, egui::Button::new(label).wrap())
                    .clicked()
                {
                    selected = Some(path.clone());
                }
            }
            if cancel {
                self.candidates = None;
                self.error = None;
            } else if let Some(path) = selected {
                let root = root.to_owned();
                self.start(ui, move || {
                    skills::install(&root, &path, false)?;
                    Ok(None)
                });
            }
        } else if let Some(url) = &mut self.url {
            description(
                ui,
                tr(
                    "Укажите HTTPS-ссылку на публичный репозиторий, папку или файл SKILL.md. Для импорта нужен Git.",
                    "Use an HTTPS link to a public repository, folder, or SKILL.md file. Import requires Git.",
                ),
            );
            let input = ui
                .add_enabled_ui(writable, |ui| {
                    field(
                        ui,
                        tr("Ссылка на GitHub", "GitHub URL"),
                        url,
                        tr(
                            "https://github.com/owner/repo",
                            "https://github.com/owner/repo",
                        ),
                    )
                })
                .inner;
            if std::mem::take(&mut self.focus_url) && writable {
                input.request_focus();
            }
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let valid = writable && !url.trim().is_empty();
            let (submit, cancel) = ui
                .horizontal_wrapped(|ui| {
                    let submit = primary(ui, valid, tr("Импортировать", "Import")).clicked();
                    (submit, ui.button(tr("Отмена", "Cancel")).clicked())
                })
                .inner;
            if cancel {
                self.url = None;
                self.error = None;
            } else if valid && (submit || enter) {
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
        }
    }

    fn installed(&mut self, ui: &mut Ui, root: &Path, enabled: bool) {
        let library = match self.library.get_or_insert_with(|| {
            skills::list(root)
                .map(Option::unwrap_or_default)
                .map_err(|error| error.to_string())
        }) {
            Ok(library) => library,
            Err(error) => {
                ui.colored_label(red_color(), error.as_str());
                if ui.button(tr("Повторить", "Retry")).clicked() {
                    self.refresh();
                }
                return;
            }
        };
        if library.is_empty() {
            section_title(ui, tr("Скиллов пока нет", "No skills yet"));
            description(
                ui,
                tr(
                    "Добавьте файл SKILL.md или импортируйте скилл с GitHub. Если у скилла есть шаблоны или скрипты, выберите всю папку.",
                    "Add a SKILL.md file or import a skill from GitHub. Choose the whole folder to include templates or scripts.",
                ),
            );
            return;
        }
        section_title(
            ui,
            &format!("{} ({})", tr("Установленные", "Installed"), library.len()),
        );
        if (library.len() >= 6 || !self.filter.is_empty()) && search(ui, &mut self.filter) {
            self.confirm = None;
        }
        let query = self.filter.trim().to_lowercase();
        let mut any = false;
        let mut removed = false;
        for skill in library {
            if !query.is_empty()
                && !skill.name.to_lowercase().contains(&query)
                && !skill.description.to_lowercase().contains(&query)
            {
                continue;
            }
            if any {
                ui.separator();
            }
            any = true;
            ui.push_id(&skill.name, |ui| {
                if self.confirm.as_ref() != Some(&skill.name) {
                    if skill_row(ui, skill, enabled) {
                        self.confirm = Some(skill.name.clone());
                    }
                    return;
                }
                ui.label(semibold(&skill.name));
                description(
                    ui,
                    tr(
                        "Удалить скилл и все его файлы из общей библиотеки?",
                        "Remove this skill and all its files from the shared library?",
                    ),
                );
                if let Some(delete) =
                    delete_buttons(ui, enabled, tr("Удалить скилл", "Remove skill"))
                {
                    self.confirm = None;
                    if delete {
                        self.error = skills::remove(skill).err();
                        removed = self.error.is_none();
                    }
                }
                if !skill.description.is_empty() {
                    description(ui, &skill.description);
                }
            });
        }
        if !any {
            description(ui, tr("Скиллы не найдены.", "No matching skills."));
        }
        if removed {
            self.library = None;
            ui.ctx().request_repaint();
        }
    }
}

fn search(ui: &mut Ui, filter: &mut String) -> bool {
    ui.horizontal(|ui| {
        let clear = !filter.is_empty();
        let mut width = ui.available_width();
        if clear {
            width -= CONTROL_HEIGHT + ui.spacing().item_spacing.x;
        }
        let hint = tr(
            "Поиск по названию или описанию",
            "Search by name or description",
        );
        let input = ui
            .add_sized([width, CONTROL_HEIGHT], text_field(filter).hint_text(hint))
            .on_hover_text(hint);
        if clear
            && icon(
                ui,
                Icon::Close,
                tr("Очистить поиск", "Clear search"),
                CONTROL_HEIGHT,
            )
            .clicked()
        {
            filter.clear();
            input.request_focus();
            return true;
        }
        input.changed()
    })
    .inner
}

fn skill_row(ui: &mut Ui, skill: &Skill, enabled: bool) -> bool {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), CONTROL_HEIGHT),
        Layout::right_to_left(Align::Center),
        |ui| {
            let remove = ui.add_enabled(enabled, egui::Button::new(tr("Удалить…", "Remove…")));
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                if skill.description.is_empty() {
                    ui.add_space(
                        (CONTROL_HEIGHT - ui.text_style_height(&egui::TextStyle::Body)) * 0.5,
                    );
                }
                ui.add(egui::Label::new(semibold(&skill.name)).wrap());
                if !skill.description.is_empty() {
                    description(ui, &skill.description);
                }
            });
            remove.clicked()
        },
    )
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Pos2, RawInput, Rect, Shape};

    #[test]
    fn narrow_library_keeps_remove_buttons_beside_their_skills() {
        let ctx = Context::default();
        super::super::chrome::fonts(&ctx);
        super::super::chrome::theme(&ctx);
        let window = Rect::from_min_size(Pos2::ZERO, vec2(410.0, 620.0));
        let names = ["first-skill", "second-skill"];
        let skills = names.map(|name| Skill {
            name: name.into(),
            description: "Short description".into(),
            path: Default::default(),
        });
        let mut editor = Editor {
            library: Some(Ok(Vec::from(skills))),
            ..Default::default()
        };
        let output = ctx.run(
            RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    editor.show(ui, Path::new(""), true);
                });
            },
        );
        let positions = |label: &str| {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        let rect = text.galley.rect.translate(text.pos.to_vec2());
                        assert!(
                            window.contains_rect(rect) && clipped.clip_rect.contains_rect(rect)
                        );
                        Some(rect.center())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let buttons = positions(tr("Удалить…", "Remove…"));
        assert_eq!(buttons.len(), names.len());
        assert!((CONTROL_HEIGHT..3.0 * CONTROL_HEIGHT).contains(&(buttons[1].y - buttons[0].y)));
        for (name, button) in names.into_iter().zip(buttons) {
            let title = positions(name)[0];
            assert!(title.x < button.x && (title.y - button.y).abs() < CONTROL_HEIGHT * 0.5);
        }
    }
}
