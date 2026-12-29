mod appearance;
mod import;
mod mcp_editor;
mod skills_editor;

pub(super) use appearance::accents;
use super::{
    Aero,
    chrome::{
        self, CONTROL_HEIGHT, Icon, TEXT_FIELD_MARGIN, icon, quiet_color, red_color, semibold,
        text_color, text_field,
    },
};
use crate::{
    locale::tr,
    model::{self, Agent, Store},
};
use eframe::egui::{
    self, Align, Align2, Context, FontFamily, FontId, Frame, Key, Layout, Margin, Modifiers,
    Response, RichText, Stroke, Ui, vec2,
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct SettingsView {
    pub(super) open: bool,
    tab: Tab,
    focus_tab: bool,
    accent_hex: String,
    agent_form: Option<AgentForm>,
    mcp: mcp_editor::Editor,
    skills: skills_editor::Editor,
    import: import::Editor,
}

impl SettingsView {
    pub(super) fn offer_import(&mut self) {
        self.import.first_run = true;
        self.select(Tab::Import);
        self.open = true;
    }

    pub(super) fn open(&mut self) {
        self.mcp.refresh_on_open();
        self.skills.refresh();
        self.focus_tab = true;
        self.open = true;
    }

    fn dismiss_confirmation(&mut self) -> bool {
        match self.tab {
            Tab::Appearance | Tab::Import => false,
            #[cfg(all(windows, target_arch = "x86_64"))]
            Tab::Updates => false,
            Tab::Agents => self
                .agent_form
                .as_mut()
                .is_some_and(|form| std::mem::take(&mut form.confirm_delete)),
            Tab::Mcp => self.mcp.dismiss_confirmation(),
            Tab::Skills => self.skills.dismiss_confirmation(),
        }
    }

    fn select(&mut self, tab: Tab) {
        if self.tab != tab {
            self.dismiss_confirmation();
            self.mcp.leave();
            self.tab = tab;
            if tab == Tab::Import {
                self.import.discover();
            }
        }
    }

    fn close(&mut self) {
        self.dismiss_confirmation();
        self.mcp.leave();
        self.open = false;
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Default)]
enum Tab {
    #[default]
    Appearance,
    Agents,
    Skills,
    Mcp,
    #[cfg(all(windows, target_arch = "x86_64"))]
    Updates,
    Import,
}

fn tabs() -> impl ExactSizeIterator<Item = (Tab, Icon, &'static str, Key)> {
    [
        (
            Tab::Appearance,
            Icon::Appearance,
            tr("Внешний вид", "Appearance"),
            Key::Num1,
        ),
        (Tab::Agents, Icon::Agents, tr("Агенты", "Agents"), Key::Num2),
        (Tab::Skills, Icon::Skills, tr("Скиллы", "Skills"), Key::Num3),
        (Tab::Mcp, Icon::Connect, tr("MCP", "MCP"), Key::Num4),
        #[cfg(all(windows, target_arch = "x86_64"))]
        (
            Tab::Updates,
            Icon::Refresh,
            tr("Обновления", "Updates"),
            Key::Num5,
        ),
        (Tab::Import, Icon::Archive, tr("Импорт", "Import"), Key::Num6),
    ]
    .into_iter()
}

#[derive(Default)]
struct AgentForm {
    id: Option<String>,
    name: String,
    program: String,
    args: Vec<String>,
    focus_name: bool,
    confirm_delete: bool,
}

impl Aero {
    pub(super) fn close_settings(&mut self) {
        if self.settings_view.import.busy() {
            return;
        }
        if self.settings_view.import.first_run {
            if self.store.as_ref().is_some_and(|store| store.is_new()) {
                self.changed();
                self.persist();
            }
            self.settings_view.import = Default::default();
            self.settings_view.tab = Tab::Appearance;
        }
        self.settings_view.close();
        self.focus_input = self.state.selected.is_some();
    }

    pub(super) fn settings_shortcuts(&mut self, ctx: &Context) {
        if self.settings_view.import.busy() {
            return;
        }
        if !self.settings_view.import.first_run {
            self.settings_zoom_shortcuts(ctx);
            if egui::Popup::is_any_open(ctx) {
                return;
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if !self.settings_view.dismiss_confirmation() {
                self.close_settings();
            }
            return;
        }
        if self.settings_view.import.first_run {
            return;
        }
        for (tab, _, _, key) in tabs() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                self.settings_view.select(tab);
                self.settings_view.focus_tab = true;
                return;
            }
        }
    }

    pub(super) fn settings_page(&mut self, ctx: &Context) {
        self.finish_import(Some(ctx));
        let first_run = self.settings_view.import.first_run;
        let wide = !first_run && ctx.content_rect().width() >= 840.0;
        if wide {
            egui::SidePanel::left("settings-navigation")
                .resizable(false)
                .exact_width(224.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(chrome::side_color()).inner_margin(12))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.settings_navigation(ui, true));
                });
        } else if !first_run {
            egui::TopBottomPanel::top("settings-navigation-compact")
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(chrome::side_color())
                        .inner_margin(Margin::symmetric(8, 4)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| self.settings_navigation(ui, false));
                });
        }
        let outer = Frame::new()
            .fill(chrome::side_color())
            .inner_margin(Margin {
                left: if wide { 0 } else { 8 },
                right: 8,
                top: if wide { 8 } else { 4 },
                bottom: 8,
            });
        let body = Frame::new()
            .fill(chrome::base_color())
            .corner_radius(16)
            .inner_margin(8);
        egui::CentralPanel::default().frame(outer).show(ctx, |ui| {
            body.show(ui, |ui| self.settings_panel(ui));
        });
    }

    fn settings_panel(&mut self, ui: &mut Ui) {
        ui.set_min_size(ui.available_size());
        let tab = self.settings_view.tab;
        let first_run = self.settings_view.import.first_run;
        let space = if first_run {
            ((ui.available_height() - self.settings_view.import.form_height()) * 0.45).max(8.0)
        } else {
            10.0
        };
        let editing = match tab {
            Tab::Appearance => false,
            Tab::Import => self.settings_view.import.showing_report(),
            #[cfg(all(windows, target_arch = "x86_64"))]
            Tab::Updates => false,
            Tab::Agents => self.settings_view.agent_form.is_some(),
            Tab::Mcp => self.settings_view.mcp.is_editing(),
            Tab::Skills => self.settings_view.skills.is_editing(),
        };
        egui::ScrollArea::vertical()
            .id_salt(("settings-content", tab, editing))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let inset = if ui.available_width() >= 700.0 {
                    24.0
                } else {
                    12.0
                };
                let maximum = if tab == Tab::Import { 560.0 } else { 800.0 };
                let width = (ui.available_width() - 2.0 * inset).clamp(1.0, maximum);
                ui.vertical_centered(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(width);
                            ui.add_space(space);
                            self.settings_content(ui, tab);
                            ui.add_space(12.0);
                        },
                    );
                });
                // Re-reading a response during a click can revoke focus requested by the popup.
                if !ui.input(|i| i.pointer.any_click())
                    && let Some(id) = ui.memory(|m| m.focused())
                    && let Some(focus) = ui.ctx().read_response(id)
                    && focus.gained_focus()
                    && focus.layer_id == ui.layer_id()
                    && ui.min_rect().contains(focus.rect.center())
                {
                    focus.scroll_to_me(None);
                }
            });
    }

    fn settings_content(&mut self, ui: &mut Ui, tab: Tab) {
        if let Some(error) = &self.storage_error {
            ui.colored_label(red_color(), error);
        }
        let writable = self.store.is_some();
        match tab {
            Tab::Appearance => self.appearance(ui),
            Tab::Import => self.import_page(ui),
            #[cfg(all(windows, target_arch = "x86_64"))]
            Tab::Updates => self.updates(ui, writable),
            Tab::Agents => self.agents(ui, writable),
            Tab::Mcp => match Store::mcp_path() {
                Ok(path) => self.settings_view.mcp.show(ui, &path, writable),
                Err(error) => {
                    ui.colored_label(red_color(), error.to_string());
                }
            },
            Tab::Skills => match Store::data_dir() {
                Ok(path) => self
                    .settings_view
                    .skills
                    .show(ui, &path.join("skills"), writable),
                Err(error) => {
                    ui.colored_label(red_color(), error.to_string());
                }
            },
        }
    }

    fn settings_navigation(&mut self, ui: &mut Ui, wide: bool) {
        if self.settings_view.import.busy() {
            ui.disable();
        }
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let back = tr("Вернуться к чатам (Esc)", "Back to chats (Esc)");
        let response = if wide {
            chrome::wide_button(
                ui,
                Icon::Back,
                tr("К чатам", "Back to chats"),
                tr("Esc", "Esc"),
            )
            .on_hover_text(back)
        } else {
            icon(ui, Icon::Back, back, CONTROL_HEIGHT)
        };
        if response.clicked() {
            self.close_settings();
        }
        if wide {
            ui.add_space(14.0);
            Frame::new()
                .inner_margin(Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr("Настройки", "Settings"))
                            .family(FontFamily::Name("display".into()))
                            .size(24.0)
                            .color(text_color()),
                    );
                });
            ui.add_space(10.0);
        }
        let tabs = tabs();
        let icons = wide || ui.available_size_before_wrap().x >= 109.0 * tabs.len() as f32;
        let focus = std::mem::take(&mut self.settings_view.focus_tab);
        for (tab, kind, title, key) in tabs {
            let selected = self.settings_view.tab == tab;
            let label = if !icons && tab == Tab::Appearance {
                tr("Вид", "Appearance")
            } else {
                title
            };
            let row = if !icons {
                ui.spacing_mut().button_padding.x = 6.0;
                ui.add(egui::Button::selectable(selected, label).corner_radius(8))
            } else if wide {
                chrome::navigation_row(ui, label, Some(kind), selected, ui.available_width())
            } else {
                let font = FontId::new(13.5, FontFamily::Name("medium".into()));
                let text = ui
                    .painter()
                    .layout_no_wrap(label.into(), font, text_color());
                chrome::navigation_row(ui, label, Some(kind), selected, text.size().x + 44.0)
            };
            if focus && selected {
                row.request_focus();
            }
            let hint = ui
                .ctx()
                .format_shortcut(&egui::KeyboardShortcut::new(Modifiers::COMMAND, key));
            if wide {
                ui.painter().text(
                    row.rect.right_center() - vec2(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    &hint,
                    FontId::proportional(11.5),
                    quiet_color(),
                );
            }
            if row.on_hover_text(format!("{title} ({hint})")).clicked() {
                self.settings_view.select(tab);
            }
        }
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn updates(&mut self, ui: &mut Ui, writable: bool) {
        use crate::update::Status;

        page_header(ui, tr("Обновления", "Updates"), |ui| {
            description(
                ui,
                &format!(
                    "{} {}",
                    tr("Версия Aero", "Aero version"),
                    env!("CARGO_PKG_VERSION")
                ),
            );
        });
        ui.add_space(8.0);
        let checkbox = egui::Checkbox::new(
            &mut self.state.settings.auto_update,
            tr(
                "Проверять и устанавливать обновления автоматически",
                "Automatically check for and install updates",
            ),
        );
        if ui.add_enabled(writable, checkbox).changed() {
            self.changed();
        }
        if !writable {
            return;
        }
        if !self.state.settings.auto_update {
            description(
                ui,
                tr(
                    "Aero не будет обращаться к GitHub за обновлениями.",
                    "Aero won’t contact GitHub for updates.",
                ),
            );
            return;
        }
        if cfg!(debug_assertions) {
            description(
                ui,
                tr(
                    "В отладочных сборках проверка обновлений не выполняется.",
                    "Debug builds do not check for updates.",
                ),
            );
            return;
        }
        description(
            ui,
            tr(
                "Aero ищет стабильные версии на GitHub при запуске и каждые 6 часов. Обновления вступают в силу при следующем запуске.",
                "Aero checks GitHub for stable releases at startup and every 6 hours. Updates take effect the next time you open Aero.",
            ),
        );
        section_break(ui);
        match &self.updater.status {
            Status::Checking => {
                description(ui, tr("Проверяем обновления…", "Checking for updates…"))
            }
            Status::Downloading(version) => description(
                ui,
                &format!("{} Aero {version}…", tr("Загружаем", "Downloading")),
            ),
            Status::Preparing => {
                description(ui, tr("Готовим обновление…", "Preparing the update…"))
            }
            Status::Current => description(
                ui,
                tr("Установлена последняя версия.", "Aero is up to date."),
            ),
            Status::Installed(version) => description(
                ui,
                &format!(
                    "Aero {version} {}",
                    tr(
                        "уже установлена. Перезапустите Aero, когда будет удобно.",
                        "is installed. Restart Aero when convenient."
                    )
                ),
            ),
            Status::Failed(error) => {
                ui.colored_label(
                    red_color(),
                    format!(
                        "{}: {error}",
                        tr("Не удалось обновить Aero", "Could not update Aero")
                    ),
                );
            }
        }
    }

    fn agents(&mut self, ui: &mut Ui, writable: bool) {
        let draft = &mut self.settings_view.agent_form;
        let Some(form) = draft else {
            let add = page_header(
                ui,
                tr("Профили агентов", "Agent profiles"),
                |ui| primary(ui, writable, tr("Добавить профиль", "Add profile")),
            );
            if add.clicked() {
                *draft = Some(AgentForm {
                    focus_name: true,
                    ..Default::default()
                });
            }
            ui.add_space(8.0);
            section_title(ui, tr("Свои профили", "Custom profiles"));
            if self.state.agents.is_empty() {
                description(
                    ui,
                    tr(
                        "Добавьте агента с поддержкой ACP через stdio. Для запуска понадобится команда или путь к программе.",
                        "Add an agent that supports ACP over stdio. You’ll need its launch command or executable path.",
                    ),
                );
            }
            for (index, agent) in self.state.agents.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                if profile_row(ui, &agent.name, &agent.program, writable) {
                    *draft = Some(AgentForm {
                        id: Some(agent.id.clone()),
                        name: agent.name.clone(),
                        program: agent.program.clone(),
                        args: agent.args.clone(),
                        focus_name: true,
                        confirm_delete: false,
                    });
                }
            }
            section_break(ui);
            section_title(ui, tr("Встроенные", "Built-in"));
            for (index, agent) in model::presets().into_iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                let command = format!("{} {}", agent.program, agent.args.join(" "));
                profile_row(ui, &agent.name, &command, false);
            }
            return;
        };
        heading(
            ui,
            if form.id.is_some() {
                tr("Редактировать профиль", "Edit profile")
            } else {
                tr("Новый профиль", "New profile")
            },
        );
        description(
            ui,
            tr(
                "Агент должен поддерживать ACP через stdio. Изменения не затронут существующие чаты.",
                "The agent must support ACP over stdio. Changes won’t affect existing chats.",
            ),
        );
        ui.add_space(8.0);
        let name = field(
            ui,
            tr("Название", "Name"),
            &mut form.name,
            tr("Мой агент", "My agent"),
        );
        if std::mem::take(&mut form.focus_name) {
            name.request_focus();
        }
        executable_field(
            ui,
            tr("Исполняемый файл или команда", "Executable or command"),
            &mut form.program,
            tr("agent.exe", "agent.exe"),
        );
        arguments(ui, &mut form.args);
        section_break(ui);
        if form.confirm_delete {
            description(
                ui,
                tr(
                    "Удалить профиль из списка? Существующие чаты его сохранят.",
                    "Remove this profile from the list? Existing chats will keep it.",
                ),
            );
            match delete_buttons(ui, writable, tr("Удалить профиль", "Delete profile"))
            {
                Some(true) => {
                    self.state
                        .agents
                        .retain(|agent| Some(&agent.id) != form.id.as_ref());
                    *draft = None;
                    self.changed();
                }
                Some(false) => form.confirm_delete = false,
                None => {}
            }
            return;
        }
        let valid = writable && !form.name.trim().is_empty() && !form.program.trim().is_empty();
        match form_actions(
            ui,
            tr("Сохранить профиль", "Save profile"),
            valid,
            form.id.is_some(),
            tr(
                "Укажите название и команду запуска.",
                "Enter a name and a launch command.",
            ),
        ) {
            FormAction::Save => {
                let agent = Agent {
                    id: form
                        .id
                        .clone()
                        .unwrap_or_else(|| Uuid::new_v4().to_string()),
                    name: form.name.trim().into(),
                    program: form.program.trim().into(),
                    args: std::mem::take(&mut form.args),
                };
                if let Some(existing) = self.state.agents.iter_mut().find(|a| a.id == agent.id) {
                    *existing = agent;
                } else {
                    self.state.agents.push(agent);
                }
                *draft = None;
                self.changed();
            }
            FormAction::Cancel => *draft = None,
            FormAction::Delete => form.confirm_delete = true,
            FormAction::None => {}
        }
    }
}

fn heading(ui: &mut Ui, title: &str) {
    ui.label(semibold(title).size(24.0).color(text_color()));
}

fn page_header<R>(ui: &mut Ui, title: &str, action: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.available_width() < 384.0 {
        heading(ui, title);
        return action(ui);
    }
    ui.horizontal(|ui| {
        heading(ui, title);
        ui.with_layout(Layout::right_to_left(Align::Center), action)
            .inner
    })
    .inner
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.label(semibold(title).size(16.0).color(text_color()));
}

fn description(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.5).color(quiet_color()));
}

fn section_break(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(14.0));
}

fn choices<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let before = *value;
    Frame::new()
        .fill(chrome::side_color())
        .corner_radius(10)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = 30.0;
            ui.spacing_mut().button_padding = vec2(4.0, 4.0);
            ui.visuals_mut().selection.bg_fill = chrome::active();
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            ui.horizontal(|ui| {
                let count = options.len() as f32;
                let width =
                    (ui.available_width() - (count - 1.0) * ui.spacing().item_spacing.x) / count;
                for &(option, label) in options {
                    let selected = *value == option;
                    let text = if selected {
                        semibold(label).size(13.5).color(text_color())
                    } else {
                        RichText::new(label).color(quiet_color())
                    };
                    let button = egui::Button::selectable(selected, text).corner_radius(7);
                    let response = ui.add_sized([width, 30.0], button);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            ui.is_enabled(),
                            selected,
                            label,
                        )
                    });
                    if response.clicked() {
                        *value = option;
                    }
                }
            });
        });
    *value != before
}

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) -> egui::Response {
    let label = ui.label(semibold(label));
    ui.add(
        text_field(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id)
}

fn executable_field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    let label = ui.label(semibold(label));
    ui.horizontal(|ui| {
        let width = ui.available_width()
            - CONTROL_HEIGHT
            - ui.spacing().item_spacing.x
            - TEXT_FIELD_MARGIN.sum().x;
        ui.add(text_field(value).hint_text(hint).desired_width(width))
            .labelled_by(label.id);
        if icon(
            ui,
            Icon::Open,
            tr("Выбрать файл…", "Browse…"),
            CONTROL_HEIGHT,
        )
        .clicked()
            && let Some(path) = rfd::FileDialog::new().pick_file()
        {
            *value = path.to_string_lossy().into_owned();
        }
    });
}

pub(super) fn primary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    ui.scope(|ui| {
        if !enabled {
            ui.visuals_mut().disabled_alpha = 0.75;
            return ui.add_enabled(
                false,
                egui::Button::new(semibold(text).color(quiet_color())).stroke(Stroke::NONE),
            );
        }
        let accent = chrome::mint();
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = accent;
        widgets.inactive.bg_stroke = Stroke::NONE;
        widgets.hovered.weak_bg_fill = accent.lerp_to_gamma(text_color(), 0.15);
        widgets.hovered.bg_stroke = Stroke::new(1.0_f32, text_color());
        widgets.active.weak_bg_fill = accent.lerp_to_gamma(text_color(), 0.25);
        ui.add(egui::Button::new(
            semibold(text).color(chrome::base_color()),
        ))
    })
    .inner
}

enum FormAction {
    None,
    Save,
    Cancel,
    Delete,
}

fn form_actions(ui: &mut Ui, save: &str, valid: bool, editing: bool, required: &str) -> FormAction {
    let mut action = FormAction::None;
    ui.horizontal_wrapped(|ui| {
        let submit = primary(ui, valid, save)
            .on_hover_text(tr("Сохранить (Ctrl+Enter)", "Save (Ctrl+Enter)"))
            .on_disabled_hover_text(required);
        if submit.clicked()
            || (valid
                && ui.is_enabled()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)))
        {
            action = FormAction::Save;
        }
        if ui.button(tr("Отмена", "Cancel")).clicked() {
            action = FormAction::Cancel;
        }
        if editing {
            let delete =
                egui::Button::new(RichText::new(tr("Удалить…", "Delete…")).color(red_color()))
                    .frame_when_inactive(false);
            let response = if ui.available_size_before_wrap().x >= 108.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(delete))
                    .inner
            } else {
                ui.add(delete)
            };
            if response.clicked() {
                action = FormAction::Delete;
            }
        }
    });
    action
}

fn delete_buttons(ui: &mut Ui, enabled: bool, label: &str) -> Option<bool> {
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Отмена", "Cancel")).clicked() {
            return Some(false);
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(semibold(label).color(red_color())),
        )
        .clicked()
        .then_some(true)
    })
    .inner
}

fn profile_row(ui: &mut Ui, name: &str, detail: &str, editable: bool) -> bool {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 42.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            let edit = editable && ui.button(tr("Изменить", "Edit")).clicked();
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(egui::Label::new(semibold(name)).truncate())
                    .on_hover_text(name);
                ui.add(
                    egui::Label::new(RichText::new(detail).monospace().color(quiet_color()))
                        .truncate(),
                )
                .on_hover_text(detail);
            });
            edit
        },
    )
    .inner
}

fn arguments(ui: &mut Ui, args: &mut Vec<String>) {
    ui.label(semibold(tr("Аргументы запуска", "Launch arguments")));
    description(
        ui,
        tr(
            "Каждый аргумент вводите в отдельное поле.",
            "Enter one argument per field.",
        ),
    );
    let id = ui.id().with("arguments");
    let mut remove = None;
    for (index, arg) in args.iter_mut().enumerate() {
        ui.push_id(("argument", index), |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width()
                    - ui.spacing().item_spacing.x
                    - CONTROL_HEIGHT
                    - TEXT_FIELD_MARGIN.sum().x;
                let hint = format!("{} {}", tr("Аргумент", "Argument"), index + 1);
                ui.add(
                    text_field(arg)
                        .id(id.with(index))
                        .desired_width(width)
                        .hint_text(&hint),
                )
                .on_hover_text(hint);
                if icon(
                    ui,
                    Icon::Close,
                    tr("Удалить аргумент", "Remove argument"),
                    CONTROL_HEIGHT,
                )
                .clicked()
                {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        args.remove(index);
    }
    if ui.button(tr("Добавить аргумент", "Add argument")).clicked() {
        ui.memory_mut(|m| m.request_focus(id.with(args.len())));
        args.push(String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, FullOutput, PointerButton, Pos2, RawInput, Rect, Shape};

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn visible_label(output: &FullOutput, label: &str) -> Rect {
        output
            .shapes
            .iter()
            .find_map(|item| {
                let Shape::Text(text) = &item.shape else {
                    return None;
                };
                if text.galley.text() != label {
                    return None;
                }
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                assert!(
                    !text.galley.elided && item.clip_rect.contains_rect(rect),
                    "clipped {label}: {rect:?}"
                );
                Some(rect)
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    }

    fn render_settings(
        ctx: &Context,
        size: egui::Vec2,
    ) -> impl Fn(&mut Aero, Vec<Event>) -> FullOutput {
        move |app, events| {
            ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    if app.settings_view.open {
                        app.title_bar(ctx);
                        app.settings_page(ctx);
                    }
                },
            )
        }
    }

    fn click(render: &impl Fn(&mut Aero, Vec<Event>) -> FullOutput, app: &mut Aero, pos: Pos2) {
        for pressed in [true, false] {
            render(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[test]
    fn compact_navigation_and_theme_previews_work_at_minimum_width_with_max_zoom() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let render = render_settings(&ctx, vec2(680.0, 480.0) / 1.5);
        render(&mut app, vec![key(Key::Comma, Modifiers::COMMAND)]);
        let output = render(&mut app, vec![]);
        let row = visible_label(&output, tr("Агенты", "Agents"));
        for label in [
            tr("Скиллы", "Skills"),
            "MCP",
            #[cfg(all(windows, target_arch = "x86_64"))]
            tr("Обновления", "Updates"),
            tr("Импорт", "Import"),
        ] {
            assert!(
                row.y_range()
                    .contains(visible_label(&output, label).center().y)
            );
        }
        visible_label(&output, tr("Графит", "Graphite"));
        let pos = visible_label(&output, tr("Светлая", "Light")).center() - vec2(0.0, 48.0);
        click(&render, &mut app, pos);
        assert!(app.state.settings.theme == model::Theme::Light);
        assert!(!ctx.style().visuals.dark_mode);
        assert!(app.save_at.is_some());
        render(&mut app, vec![key(Key::Num2, Modifiers::COMMAND)]);
        assert!(app.settings_view.tab == Tab::Agents);
        render(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!app.settings_view.open);
    }

    #[test]
    fn first_run_can_be_skipped_and_import_reopened_without_selecting_an_agent() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("Zed");
        let conversations = source.join("conversations");
        std::fs::create_dir_all(&conversations).unwrap();
        std::fs::write(conversations.join("context.zed.json"),
            r#"{"summary":"Example","text":"Hello","messages":[{"start":0,"metadata":{"role":"user"}}]}"#).unwrap();
        let ctx = Context::default();
        let store = Store::open(&temp.path().join("Aero")).unwrap();
        let mut app = Aero::with_state(&ctx, store.load().unwrap(), Some(store), None);
        app.settings_view.offer_import();
        app.settings_view.import.source = Some(model::zed::Source::from_folder(source.clone()));
        let render = render_settings(&ctx, vec2(680.0, 480.0));
        let output = render(&mut app, vec![]);
        visible_label(&output, tr("Перенести", "Import"));
        visible_label(&output, tr("Пропустить", "Skip"));
        render(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!app.settings_view.open);
        let store = app.store.as_ref().unwrap();
        assert!(!store.is_new());
        assert!(store.load().unwrap().standalone.is_none());
        assert!(!store.directory().join("zed").exists());

        render(&mut app, vec![key(Key::Comma, Modifiers::COMMAND)]);
        render(&mut app, vec![key(Key::Num6, Modifiers::COMMAND)]);
        app.settings_view.import.source = Some(model::zed::Source::from_folder(source));
        let render = render_settings(&ctx, vec2(1080.0, 620.0));
        let output = render(&mut app, vec![]);
        click(&render, &mut app, visible_label(&output, tr("Перенести", "Import")).center());
        app.finish_import(None);
        app.persist();
        let output = render(&mut app, vec![]);
        visible_label(&output, tr("Перенесено в Aero", "Imported into Aero"));
        let restored = app.store.as_ref().unwrap().load().unwrap();
        assert!(restored.selected.is_none() && app.runtime.is_empty());
        assert_eq!(restored.standalone.unwrap().chats[0].title, "Example");
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn update_checks_can_be_disabled_from_compact_settings() {
        let ctx = Context::default();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let mut app = Aero::with_state(&ctx, store.load().unwrap(), Some(store), None);
        let render = render_settings(&ctx, vec2(680.0, 480.0) / 1.5);
        render(&mut app, vec![key(Key::Comma, Modifiers::COMMAND)]);
        let output = render(&mut app, vec![]);
        visible_label(&output, tr("Обновления", "Updates"));
        render(&mut app, vec![key(Key::Num5, Modifiers::COMMAND)]);
        let output = render(&mut app, vec![]);
        let checkbox = visible_label(
            &output,
            tr(
                "Проверять и устанавливать обновления автоматически",
                "Automatically check for and install updates",
            ),
        );
        click(&render, &mut app, checkbox.center());
        assert!(app.save_at.is_some());
        app.persist();
        let restored = app.store.as_ref().unwrap().load().unwrap();
        assert!(!restored.settings.auto_update);
    }

    #[test]
    fn custom_color_accepts_paste_on_open_and_escape_only_closes_the_picker() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let render = render_settings(&ctx, vec2(1080.0, 620.0));
        app.settings_view.open();
        let output = render(&mut app, vec![]);
        click(
            &render,
            &mut app,
            visible_label(&output, "#EB9773").center(),
        );
        render(&mut app, vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
        assert!(ctx.wants_keyboard_input());
        render(&mut app, vec![Event::Paste("#12abCD".into())]);
        assert_eq!(app.state.settings.accent, [0x12, 0xab, 0xcd]);
        render(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(app.settings_view.open);
    }

    #[test]
    fn zoom_shortcuts_change_the_displayed_and_saved_scale_together() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let render = render_settings(&ctx, vec2(1320.0, 820.0));
        app.settings_view.open();
        render(&mut app, vec![]);
        for (shortcut, percent) in [(Key::Equals, 110), (Key::Num0, 100), (Key::Minus, 90)] {
            render(&mut app, vec![key(shortcut, Modifiers::COMMAND)]);
            let output = render(&mut app, vec![]);
            visible_label(&output, &format!("{percent}%"));
            assert_eq!(ctx.zoom_factor(), percent as f32 / 100.0);
            assert_eq!(app.state.settings.zoom, ctx.zoom_factor());
        }
    }

    #[test]
    fn zoom_menu_returns_focus_and_navigates_from_the_current_scale() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let render = render_settings(&ctx, vec2(1320.0, 820.0));
        app.settings_view.open();
        let output = render(&mut app, vec![]);
        click(&render, &mut app, visible_label(&output, "100%").center());
        let menu = render(&mut app, vec![]);
        visible_label(&menu, "150%");
        render(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(app.settings_view.open && !egui::Popup::is_any_open(&ctx));
        for k in [Key::Enter, Key::ArrowDown, Key::Enter] {
            render(&mut app, vec![key(k, Modifiers::NONE)]);
        }
        assert_eq!(app.state.settings.zoom, 1.1);
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn escape_dismisses_delete_without_losing_the_profile_and_ctrl_enter_saves_it() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        app.settings_view.open();
        app.settings_view.select(Tab::Agents);
        app.settings_view.agent_form = Some(AgentForm {
            name: "Custom".into(),
            id: Some("local".into()),
            program: "local-acp".into(),
            focus_name: true,
            confirm_delete: true,
            ..Default::default()
        });
        let render = |app: &mut Aero, events| {
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| app.agents(ui, true));
                },
            );
        };
        render(&mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(app.settings_view.open);
        assert!(
            !app.settings_view
                .agent_form
                .as_ref()
                .unwrap()
                .confirm_delete
        );
        render(&mut app, vec![key(Key::Enter, Modifiers::COMMAND)]);
        assert!(app.settings_view.agent_form.is_none());
        assert_eq!(app.state.agents[0].name, "Custom");
        assert_eq!(app.state.agents[0].program, "local-acp");
    }
}
