mod mcp_editor;
mod skills_editor;

use super::{
    Aero,
    chrome::{
        self, CONTROL_HEIGHT, DEFAULT_ACCENT, Icon, QUIET, RED, TEXT, TEXT_FIELD_MARGIN, icon,
        semibold, set_accent, text_field, theme,
    },
};
use crate::{
    locale::{Language, set_language, tr},
    model::{self, Agent, Store},
};
use eframe::egui::{self, Align, Context, Layout, Ui, Vec2};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct SettingsView {
    pub(super) open: bool,
    tab: Tab,
    agent_form: Option<AgentForm>,
    mcp: mcp_editor::Editor,
    skills: skills_editor::Editor,
}

impl SettingsView {
    pub(super) fn open(&mut self) {
        self.mcp.refresh_on_open();
        self.skills.refresh();
        self.open = true;
    }

    pub(super) fn close(&mut self) {
        self.mcp.leave();
        self.open = false;
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    Appearance,
    Agents,
    Mcp,
    Skills,
}

#[derive(Default)]
struct AgentForm {
    id: Option<String>,
    name: String,
    program: String,
    args: Vec<String>,
    confirm_delete: bool,
}

impl Aero {
    pub(super) fn settings_page(&mut self, ctx: &Context) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(chrome::BASE)
                    .inner_margin(egui::Margin::symmetric(20, 16)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let width = ui.available_width().min(660.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .button(tr("Назад", "Back"))
                                    .on_hover_text(tr(
                                        "Вернуться к чатам (Esc)",
                                        "Back to chats (Esc)",
                                    ))
                                    .clicked()
                                {
                                    self.settings_view.close();
                                    self.focus_input = self.state.selected.is_some();
                                }
                                ui.label(
                                    semibold(tr("Настройки", "Settings")).size(24.0).color(TEXT),
                                );
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                for (tab, label) in [
                                    (Tab::Appearance, tr("Внешний вид", "Appearance")),
                                    (Tab::Agents, tr("Агенты", "Agents")),
                                    (Tab::Skills, tr("Скиллы", "Skills")),
                                    (Tab::Mcp, tr("MCP", "MCP")),
                                ] {
                                    if ui
                                        .selectable_label(self.settings_view.tab == tab, label)
                                        .clicked()
                                    {
                                        if self.settings_view.tab != tab {
                                            self.settings_view.mcp.leave();
                                        }
                                        self.settings_view.tab = tab;
                                    }
                                }
                            });
                            ui.separator();
                            let tab = self.settings_view.tab;
                            let editing = match tab {
                                Tab::Appearance => false,
                                Tab::Agents => self.settings_view.agent_form.is_some(),
                                Tab::Mcp => self.settings_view.mcp.is_editing(),
                                Tab::Skills => self.settings_view.skills.is_editing(),
                            };
                            egui::ScrollArea::vertical()
                                .id_salt(("settings-content", tab as u8, editing))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_space(8.0);
                                    if let Some(error) = &self.storage_error {
                                        ui.colored_label(RED, error);
                                    }
                                    let writable = self.store.is_some();
                                    match tab {
                                        Tab::Appearance => self.appearance(ui),
                                        Tab::Agents => {
                                            ui.add_enabled_ui(writable, |ui| self.agents(ui)).inner
                                        }
                                        Tab::Mcp => match Store::mcp_path() {
                                            Ok(path) => {
                                                self.settings_view.mcp.show(ui, &path, writable)
                                            }
                                            Err(error) => {
                                                ui.colored_label(RED, error.to_string());
                                            }
                                        },
                                        Tab::Skills => match Store::data_dir() {
                                            Ok(path) => self.settings_view.skills.show(
                                                ui,
                                                &path.join("skills"),
                                                writable,
                                            ),
                                            Err(error) => {
                                                ui.colored_label(RED, error.to_string());
                                            }
                                        },
                                    }
                                    ui.add_space(8.0);
                                });
                        },
                    );
                });
            });
    }

    fn appearance(&mut self, ui: &mut Ui) {
        heading(ui, tr("Внешний вид", "Appearance"));
        let presets = [
            ([152, 228, 202], tr("Мята", "Mint")),
            ([125, 190, 255], tr("Небо", "Sky")),
            ([180, 160, 255], tr("Сирень", "Lilac")),
            ([255, 150, 190], tr("Роза", "Rose")),
            ([255, 176, 110], tr("Мандарин", "Tangerine")),
            ([240, 214, 110], tr("Лимон", "Lemon")),
            ([140, 220, 120], tr("Трава", "Grass")),
        ];
        let settings = &mut self.state.settings;
        let before = settings.clone();
        ui.label(semibold(tr("Язык интерфейса", "Interface language")));
        ui.horizontal_wrapped(|ui| {
            for (language, label) in [
                (Language::Ru, tr("Русский", "Russian")),
                (Language::En, tr("Английский", "English")),
            ] {
                if ui
                    .selectable_label(settings.language == language, label)
                    .clicked()
                {
                    settings.language = language;
                }
            }
        });
        section_break(ui);
        ui.label(semibold(tr("Акцентный цвет", "Accent color")));
        ui.horizontal_wrapped(|ui| {
            for (rgb, name) in presets {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                let selected = settings.accent == rgb;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        name,
                    )
                });
                let color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                ui.painter().circle_filled(rect.center(), 10.0, color);
                if selected || response.hovered() || response.has_focus() {
                    ui.painter().circle_stroke(
                        rect.center(),
                        12.5,
                        egui::Stroke::new(
                            1.5_f32,
                            if selected || response.has_focus() {
                                TEXT
                            } else {
                                QUIET
                            },
                        ),
                    );
                }
                if response.on_hover_text(name).clicked() {
                    settings.accent = rgb;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let label = ui.label(tr("Свой цвет", "Custom color"));
            ui.color_edit_button_srgb(&mut settings.accent)
                .labelled_by(label.id);
            if ui
                .add_enabled(
                    settings.accent != DEFAULT_ACCENT,
                    egui::Button::new(tr("Сбросить цвет", "Reset color")),
                )
                .clicked()
            {
                settings.accent = DEFAULT_ACCENT;
            }
        });
        section_break(ui);
        ui.label(semibold(tr("Масштаб интерфейса", "Interface zoom")));
        ui.horizontal_wrapped(|ui| {
            let percent = (settings.zoom * 100.0).round() as i32;
            if ui
                .add_enabled(percent > 80, egui::Button::new("−"))
                .on_hover_text(tr("Уменьшить масштаб", "Zoom out"))
                .clicked()
            {
                settings.zoom = (percent - 10) as f32 / 100.0;
            }
            ui.add_sized([48.0, 30.0], egui::Label::new(format!("{percent}%")));
            if ui
                .add_enabled(percent < 150, egui::Button::new("+"))
                .on_hover_text(tr("Увеличить масштаб", "Zoom in"))
                .clicked()
            {
                settings.zoom = (percent + 10) as f32 / 100.0;
            }
            if ui
                .add_enabled(
                    percent != 100,
                    egui::Button::new(tr("Вернуть 100%", "Reset to 100%")),
                )
                .clicked()
            {
                settings.zoom = 1.0;
            }
        });
        if settings.accent != before.accent {
            set_accent(settings.accent);
            theme(ui.ctx());
            self.changed();
        }
        if self.state.settings.zoom != before.zoom {
            ui.ctx().set_zoom_factor(self.state.settings.zoom);
            self.changed();
        }
        if self.state.settings.language != before.language {
            set_language(self.state.settings.language);
            ui.ctx().request_repaint();
            self.changed();
        }
    }

    fn agents(&mut self, ui: &mut Ui) {
        heading(ui, tr("Профили агентов", "Agent profiles"));
        let draft = &mut self.settings_view.agent_form;
        let Some(form) = draft else {
            ui.label(semibold(tr("Встроенные", "Built-in")));
            for agent in model::presets() {
                profile_row(
                    ui,
                    &agent.name,
                    &format!("{} {}", agent.program, agent.args.join(" ")),
                    false,
                );
                ui.separator();
            }
            section_break(ui);
            ui.label(semibold(tr("Свои профили", "Custom profiles")));
            for agent in &self.state.agents {
                if profile_row(ui, &agent.name, &agent.program, true) {
                    *draft = Some(AgentForm {
                        id: Some(agent.id.clone()),
                        name: agent.name.clone(),
                        program: agent.program.clone(),
                        args: agent.args.clone(),
                        confirm_delete: false,
                    });
                }
                ui.separator();
            }
            if ui
                .add(primary(tr("Добавить профиль", "Add profile")))
                .clicked()
            {
                *draft = Some(AgentForm::default());
            }
            return;
        };
        ui.label(semibold(if form.id.is_some() {
            tr("Редактировать профиль", "Edit profile")
        } else {
            tr("Новый профиль", "New profile")
        }));
        field(
            ui,
            tr("Название", "Name"),
            &mut form.name,
            tr("Мой агент", "My agent"),
        );
        field(
            ui,
            tr("Исполняемый файл или команда", "Executable or command"),
            &mut form.program,
            "agent.exe",
        );
        arguments(ui, &mut form.args);
        ui.add_space(8.0);
        let mut saved = false;
        let mut closed = false;
        if form.confirm_delete {
            description(
                ui,
                tr(
                    "Удалить профиль из списка? Существующие чаты его сохранят.",
                    "Remove this profile from the list? Existing chats will keep it.",
                ),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(egui::RichText::new(tr("Удалить профиль", "Delete profile")).color(RED))
                    .clicked()
                {
                    self.state
                        .agents
                        .retain(|agent| Some(&agent.id) != form.id.as_ref());
                    saved = true;
                }
                if ui.button(tr("Отмена", "Cancel")).clicked() {
                    form.confirm_delete = false;
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                let valid = !form.name.trim().is_empty() && !form.program.trim().is_empty();
                if ui
                    .add_enabled(valid, primary(tr("Сохранить профиль", "Save profile")))
                    .clicked()
                {
                    let agent = Agent {
                        id: form
                            .id
                            .clone()
                            .unwrap_or_else(|| Uuid::new_v4().to_string()),
                        name: form.name.trim().into(),
                        program: form.program.trim().into(),
                        args: std::mem::take(&mut form.args),
                    };
                    if let Some(existing) = self
                        .state
                        .agents
                        .iter_mut()
                        .find(|existing| existing.id == agent.id)
                    {
                        *existing = agent;
                    } else {
                        self.state.agents.push(agent);
                    }
                    saved = true;
                }
                closed = ui.button(tr("Отмена", "Cancel")).clicked();
                if form.id.is_some() && ui.button(tr("Удалить…", "Delete…")).clicked() {
                    form.confirm_delete = true;
                }
            });
        }
        if saved || closed {
            *draft = None;
        }
        if saved {
            self.changed();
        }
    }
}

fn heading(ui: &mut Ui, title: &str) {
    ui.label(semibold(title).size(20.0).color(TEXT));
    ui.add_space(12.0);
}

fn description(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(QUIET));
}

fn section_break(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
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

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(semibold(text).color(TEXT)).fill(chrome::active())
}

fn profile_row(ui: &mut Ui, name: &str, detail: &str, editable: bool) -> bool {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        Layout::right_to_left(Align::Center),
        |ui| {
            let edit = editable && ui.button(tr("Изменить", "Edit")).clicked();
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add(egui::Label::new(semibold(name)).truncate())
                    .on_hover_text(name);
                ui.add(egui::Label::new(egui::RichText::new(detail).small().color(QUIET)).truncate());
            });
            edit
        },
    )
    .inner
}

fn arguments(ui: &mut Ui, args: &mut Vec<String>) {
    ui.label(semibold(tr("Аргументы запуска", "Launch arguments")));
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
                        .desired_width(width)
                        .hint_text(&hint),
                );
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
        args.push(String::new());
    }
}
