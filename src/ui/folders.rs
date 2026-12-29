use super::{
    Aero, Command,
    chrome::{
        Icon, glyph, icon_toggle, mint, palette, popup_open, quiet_color, red_color, semibold,
        text_field,
    },
    menu::{self, Placement},
    settings,
};
use crate::{
    locale::tr,
    model::{FolderIcon, ProjectFolder, State, Theme},
};
use eframe::egui::{self, Context, Frame, Key, Modifiers, Response, RichText, Sense, Ui, Vec2};
use uuid::Uuid;

impl ProjectFolder {
    pub(super) fn marker(&self, theme: Theme) -> Icon {
        Icon::FolderMark(self.icon, palette(theme, self.color).accent)
    }
}

pub(super) struct Editor {
    pub folder: ProjectFolder,
    focus: bool,
    hex: String,
    filter: String,
}

impl Editor {
    pub(super) fn new(color: [u8; 3], project: Option<Uuid>) -> Self {
        Self::edit(ProjectFolder {
            id: Uuid::new_v4(),
            name: String::new(),
            color,
            icon: FolderIcon::default(),
            collapsed: false,
            projects: project.into_iter().collect(),
        })
    }

    pub(super) fn edit(folder: ProjectFolder) -> Self {
        Self {
            folder,
            focus: true,
            hex: String::new(),
            filter: String::new(),
        }
    }

    pub(super) fn show(&mut self, ctx: &Context, state: &State) -> egui::ModalResponse<bool> {
        let editing = state.folders.iter().any(|f| f.id == self.folder.id);
        egui::Modal::new(egui::Id::new(("folder-editor", self.folder.id)))
            .frame(Frame::window(&ctx.style()))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 64.0).clamp(240.0, 444.0));
                let top = ui.cursor().top();
                let title = ui.heading(if editing {
                    tr("Настроить папку", "Edit folder")
                } else {
                    tr("Новая папка", "New folder")
                });
                let field = ui
                    .horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                        glyph(
                            ui,
                            self.folder.marker(state.settings.theme),
                            rect.center(),
                            22.0,
                            mint(),
                        );
                        ui.add(
                            text_field(&mut self.folder.name)
                                .hint_text(tr("Название папки", "Folder name"))
                                .char_limit(64)
                                .desired_width(f32::INFINITY),
                        )
                        .labelled_by(title.id)
                    })
                    .inner;
                let opening = std::mem::take(&mut self.focus);
                if opening {
                    field.request_focus();
                }
                let name = self.folder.name.trim().to_lowercase();
                let duplicate = state
                    .folders
                    .iter()
                    .any(|f| f.id != self.folder.id && f.name.to_lowercase() == name);
                if duplicate {
                    ui.colored_label(
                        red_color(),
                        tr(
                            "Папка с таким названием уже есть. Выберите другое.",
                            "A folder with this name already exists. Choose another name.",
                        ),
                    );
                }
                let height = ctx.content_rect().height() - (ui.cursor().top() - top) - 112.0;
                let filterable = state.projects.len() >= 8;
                let mut body = egui::ScrollArea::vertical()
                    .max_height(height.clamp(80.0, 456.0))
                    .auto_shrink([false, !filterable]);
                if opening {
                    body = body.vertical_scroll_offset(0.0);
                }
                body.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(semibold(tr("Значок", "Icon")).size(13.0));
                    self.icons(ui, state.settings.theme);
                    ui.add_space(8.0);
                    ui.label(semibold(tr("Цвет", "Color")).size(13.0));
                    settings::accents(ui, &mut self.folder.color, &mut self.hex);
                    if !state.projects.is_empty() {
                        ui.add_space(8.0);
                        self.projects(ui, state, filterable);
                    }
                });
                ui.add_space(4.0);
                let valid = !name.is_empty() && !duplicate;
                let save = ui
                    .horizontal(|ui| {
                        let label = if editing {
                            tr("Сохранить", "Save")
                        } else {
                            tr("Создать", "Create")
                        };
                        let clicked = settings::primary(ui, valid, label)
                            .on_disabled_hover_text(tr(
                                "Введите уникальное название",
                                "Enter a unique name",
                            ))
                            .clicked();
                        if ui.button(tr("Отмена", "Cancel")).clicked() {
                            ui.close();
                        }
                        clicked
                    })
                    .inner;
                let enter = !opening
                    && !egui::Popup::is_any_open(ctx)
                    && ((field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)));
                if enter && !valid {
                    field.request_focus();
                }
                if valid && (save || enter) {
                    self.folder.name = self.folder.name.trim().to_owned();
                    return true;
                }
                false
            })
    }

    fn icons(&mut self, ui: &mut Ui, theme: Theme) {
        let color = palette(theme, self.folder.color).accent;
        ui.horizontal_wrapped(|ui| {
            for (mark, label) in [
                (FolderIcon::Folder, tr("Папка", "Folder")),
                (FolderIcon::Briefcase, tr("Портфель", "Briefcase")),
                (FolderIcon::Code, tr("Код", "Code")),
                (FolderIcon::Rocket, tr("Ракета", "Rocket")),
                (FolderIcon::Flask, tr("Колба", "Flask")),
                (FolderIcon::Book, tr("Книга", "Book")),
                (FolderIcon::Gamepad, tr("Геймпад", "Gamepad")),
                (FolderIcon::House, tr("Дом", "House")),
                (FolderIcon::Star, tr("Звезда", "Star")),
                (FolderIcon::Heart, tr("Сердце", "Heart")),
            ] {
                let selected = self.folder.icon == mark;
                let icon = Icon::FolderMark(mark, if selected { color } else { quiet_color() });
                if icon_toggle(ui, icon, label, 36.0, selected).clicked() {
                    self.folder.icon = mark;
                }
            }
        });
    }

    fn projects(&mut self, ui: &mut Ui, state: &State, filterable: bool) {
        let selected = state
            .projects
            .iter()
            .filter(|p| self.folder.projects.contains(&p.id))
            .count();
        ui.horizontal(|ui| {
            ui.label(semibold(tr("Проекты", "Projects")).size(13.0));
            ui.label(
                RichText::new(format!("{selected} / {}", state.projects.len()))
                    .small()
                    .color(quiet_color()),
            );
            if filterable {
                ui.add(
                    text_field(&mut self.filter)
                        .hint_text(tr("Найти проект", "Find a project"))
                        .desired_width(f32::INFINITY),
                );
            }
        });
        let query = self.filter.trim().to_lowercase();
        let mut found = false;
        for project in &state.projects {
            let checked = self.folder.projects.contains(&project.id);
            let label = if state
                .folder_for(project.id)
                .is_some_and(|f| f.id == self.folder.id)
            {
                project.name()
            } else {
                state.group_label(project)
            };
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                continue;
            }
            found = true;
            if ui
                .add(menu::toggle(checked, &label))
                .on_hover_text(project.path.display().to_string())
                .clicked()
            {
                if checked {
                    self.folder.projects.remove(&project.id);
                } else {
                    self.folder.projects.insert(project.id);
                }
            }
        }
        if !found {
            ui.weak(tr("Проекты не найдены", "No matching projects"));
        }
    }
}

pub(super) fn confirm_removal(ctx: &Context, folder: &ProjectFolder) -> egui::ModalResponse<bool> {
    egui::Modal::new("remove-folder".into())
        .frame(Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.0).clamp(240.0, 360.0));
            ui.heading(tr("Удалить папку?", "Delete folder?"));
            ui.add(egui::Label::new(semibold(&folder.name)).truncate())
                .on_hover_text(&folder.name);
            ui.label(tr(
                "Проекты вернутся в общий список. Чаты и файлы останутся на месте.",
                "Projects will return to the main list. Chats and files will be kept.",
            ));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Отмена", "Cancel")).clicked() {
                    ui.close();
                }
                ui.button(RichText::new(tr("Удалить папку", "Delete folder")).color(red_color()))
                    .clicked()
            })
            .inner
        })
}

impl Aero {
    pub(super) fn folder_menu(
        &self,
        row: &Response,
        more: &Response,
        index: usize,
        command: &mut Option<Command>,
    ) {
        let folder = &self.state.folders[index];
        let (trigger, placement) = if more.clicked() || popup_open(more) {
            (more, Placement::Below)
        } else {
            (row, Placement::Context)
        };
        menu::show(trigger, placement, 248.0, |menu| {
            menu.heading(&folder.name);
            if menu
                .add(menu::action(
                    Icon::Edit,
                    tr("Настроить папку…", "Edit folder…"),
                ))
                .clicked()
            {
                *command = Some(Command::EditFolder(folder.id));
            }
            if menu
                .add(menu::action(
                    Icon::Open,
                    tr("Открыть проект здесь…", "Open project here…"),
                ))
                .clicked()
            {
                *command = Some(Command::OpenInFolder(folder.id));
            }
            if self.state.folders.len() > 1 {
                if menu
                    .add_enabled(
                        index > 0,
                        menu::action(Icon::Up, tr("Переместить выше", "Move up")),
                    )
                    .clicked()
                {
                    *command = Some(Command::SwapFolders(index, index - 1));
                }
                if menu
                    .add_enabled(
                        index + 1 < self.state.folders.len(),
                        menu::action(Icon::Down, tr("Переместить ниже", "Move down")),
                    )
                    .clicked()
                {
                    *command = Some(Command::SwapFolders(index, index + 1));
                }
            }
            menu.separator();
            if menu
                .add(menu::action(
                    Icon::Trash,
                    tr("Удалить папку…", "Delete folder…"),
                ))
                .clicked()
            {
                *command = Some(Command::RemoveFolder(folder.id));
            }
        });
    }

    pub(super) fn project_destinations(
        &self,
        menu: &mut menu::Menu<'_>,
        project: Uuid,
        command: &mut Option<Command>,
    ) {
        if !self.state.folders.is_empty() {
            menu.heading(tr("Переместить в папку", "Move to folder"));
            let ungrouped = self.state.folder_for(project).is_none();
            if menu
                .add(menu::action(Icon::Minus, tr("Без папки", "No folder")).checked(ungrouped))
                .clicked()
            {
                *command = Some(Command::MoveProject(project, None));
            }
            for folder in &self.state.folders {
                let entry = menu::action(folder.marker(self.state.settings.theme), &folder.name)
                    .checked(folder.projects.contains(&project));
                if menu.add(entry).clicked() {
                    *command = Some(Command::MoveProject(project, Some(folder.id)));
                }
            }
        }
        if menu
            .add(menu::action(
                Icon::NewFolder,
                tr("В новую папку…", "Move to new folder…"),
            ))
            .clicked()
        {
            *command = Some(Command::NewFolder(Some(project)));
        }
    }
}
