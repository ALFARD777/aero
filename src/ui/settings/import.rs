use super::{Aero, chrome, description, heading, primary, red_color, section_break, section_title};
use crate::{
    locale::tr,
    model::zed::{Import, Report, Selection, Source},
    ui::markdown,
};
use eframe::egui::{self, Context, Ui};
use std::{path::Path, sync::mpsc, time::Instant};

#[derive(Default)]
pub(super) struct Editor {
    pub(super) first_run: bool,
    pub(super) source: Option<Source>,
    selection: Selection,
    work: Option<mpsc::Receiver<Result<Import, String>>>,
    saving: bool,
    report: Option<Report>,
    error: Option<String>,
}

impl Editor {
    pub(super) fn discover(&mut self) {
        if self.source.is_none() {
            self.source = Source::standard().filter(Source::available);
        }
        self.selection.preferences = self.first_run;
    }

    pub(super) fn busy(&self) -> bool {
        self.work.is_some() || self.saving
    }

    pub(super) fn showing_report(&self) -> bool {
        self.report.is_some()
    }

    pub(super) fn form_height(&self) -> f32 {
        if self.showing_report() || self.source.is_none() {
            182.0
        } else {
            390.0
        }
    }

    fn choose_source(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(tr("Папка данных Zed", "Zed data folder"))
            .pick_folder()
        else {
            return;
        };
        let source = Source::from_folder(path);
        if source.available() {
            self.source = Some(source);
            self.error = None;
        } else {
            self.source = None;
            self.error = Some(tr(
                "Данные Zed не найдены. Выберите папку с threads, conversations или extensions.",
                "No Zed data found. Choose the folder containing threads, conversations or extensions.",
            ).into());
        }
    }

    fn options(&mut self, ui: &mut Ui, writable: bool) -> bool {
        let Some(source) = &mut self.source else {
            return false;
        };
        ui.spacing_mut().interact_size.y = 26.0;
        ui.spacing_mut().button_padding.y = 4.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        description(
            ui,
            tr(
                "Выберите, что перенести. Данные в Zed останутся на месте.",
                "Choose what to import. Your data in Zed will stay where it is.",
            ),
        );
        ui.add_space(6.0);
        let change = folder(ui, tr("Данные", "Data"), &source.data);
        if folder(ui, tr("Настройки", "Settings"), &source.config)
            && let Some(path) = rfd::FileDialog::new()
                .set_title(tr("Папка настроек Zed", "Zed settings folder"))
                .pick_folder()
        {
            source.config = path;
        }
        if change {
            self.choose_source();
            return false;
        }
        section_break(ui);
        let selected = &mut self.selection;
        ui.checkbox(
            &mut selected.chats,
            tr("Чаты, черновики и проекты", "Chats, drafts and projects"),
        );
        ui.checkbox(
            &mut selected.extensions,
            tr("Установленные расширения", "Installed extensions"),
        );
        ui.checkbox(
            &mut selected.preferences,
            tr(
                "Тема, размер текста, модель и файлы настроек",
                "Theme, text size, model and configuration files",
            ),
        );
        ui.checkbox(
            &mut selected.skills,
            if source.shared_skills.is_some() {
                tr(
                    r"Скиллы, включая общие из ~\.agents\skills",
                    r"Skills, including shared skills in ~\.agents\skills",
                )
            } else {
                tr("Скиллы", "Skills")
            },
        );
        ui.checkbox(
            &mut selected.connections,
            tr(
                "Профили агентов и серверы MCP",
                "Agent profiles and MCP servers",
            ),
        );
        ui.add_space(4.0);
        if selected.extensions || selected.chats {
            description(
                ui,
                match (selected.chats, selected.extensions) {
                    (true, true) => tr(
                        "Aero сохранит копии исходных чатов и папки расширений. Плагины Zed в Aero не запускаются.",
                        "Aero keeps original chat files and extension folders. Zed plugins don’t run in Aero.",
                    ),
                    (true, false) => tr(
                        "Aero сохранит и исходные файлы чатов. История внешних агентов загрузится при открытии чата.",
                        "Aero also keeps original chat files. External agents load their history when you open a chat.",
                    ),
                    _ => tr(
                        "Aero скопирует папки расширений. Плагины Zed в Aero не запускаются.",
                        "Aero copies extension folders. Zed plugins don’t run in Aero.",
                    ),
                },
            );
        }
        if selected.connections {
            ui.colored_label(chrome::warning_color(), tr(
                "Переносите только доверенные команды. При подключении агента серверы MCP могут запускаться автоматически.",
                "Only import commands you trust. MCP servers may start automatically when an agent connects.",
            ));
        }
        ui.add_space(10.0);
        writable
            && (selected.chats
                || selected.extensions
                || selected.preferences
                || selected.skills
                || selected.connections)
    }
}

fn folder(ui: &mut Ui, label: &str, path: &Path) -> bool {
    ui.horizontal(|ui| {
        ui.add_sized(
            [82.0, 26.0],
            egui::Label::new(label).halign(egui::Align::Min),
        );
        let text = path.display().to_string();
        let button = egui::Button::new(&text)
            .truncate()
            .min_size(egui::vec2(ui.available_width(), 26.0));
        ui.add(button)
            .on_hover_text(format!(
                "{}\n{text}",
                tr("Выбрать другую папку", "Choose another folder"),
            ))
            .clicked()
    })
    .inner
}

fn summary(ui: &mut Ui, report: &Report) {
    let counts = [
        (tr("Чаты", "Chats"), report.chats),
        (
            tr("Чаты внешних агентов", "External agent chats"),
            report.external,
        ),
        (tr("Проекты", "Projects"), report.projects),
        (tr("Расширения", "Extensions"), report.extensions),
        (tr("Скиллы", "Skills"), report.skills),
        (tr("Агенты", "Agents"), report.agents),
        (tr("Серверы MCP", "MCP servers"), report.servers),
        (
            tr("Файлы и папки настроек", "Settings files and folders"),
            report.files,
        ),
    ];
    let added = report.preferences || counts.iter().any(|(_, n)| *n > 0);
    section_title(
        ui,
        if added {
            tr("Перенесено в Aero", "Imported into Aero")
        } else {
            tr("Новых данных нет", "No new data")
        },
    );
    for (label, count) in counts {
        if count != 0 {
            ui.label(format!("{label}: {count}"));
        }
    }
    if report.preferences {
        ui.label(tr(
            "Совместимые настройки применены.",
            "Compatible preferences applied.",
        ));
    }
    if report.external > 0 {
        description(
            ui,
            tr(
                "Откройте чат, чтобы запросить его историю у внешнего агента. Может понадобиться вход в аккаунт.",
                "Open a chat to request its history from the external agent. You may need to sign in.",
            ),
        );
    }
    if report.existing != 0 {
        description(
            ui,
            &format!(
                "{}: {}",
                tr("Уже в Aero", "Already in Aero"),
                report.existing
            ),
        );
    }
    if !report.issues.is_empty() {
        let label = format!(
            "{}: {}",
            tr("Не удалось перенести", "Import issues"),
            report.issues.len()
        );
        ui.collapsing(
            egui::RichText::new(label).color(chrome::warning_color()),
            |ui| {
                for issue in &report.issues {
                    ui.label(issue);
                }
            },
        );
    }
}

impl Aero {
    fn start_import(&mut self, ctx: &Context) {
        let editor = &mut self.settings_view.import;
        let (Some(store), Some(source)) = (self.store.clone(), editor.source.clone()) else {
            return;
        };
        let selection = editor.selection;
        let snapshot = self.state.clone();
        let (send, receive) = mpsc::channel();
        let repaint = ctx.clone();
        editor.error = None;
        match std::thread::Builder::new().spawn(move || {
            let import = Import::read(&source, store.directory(), selection, &snapshot);
            let _ = send.send(import);
            repaint.request_repaint();
        }) {
            Ok(_) => editor.work = Some(receive),
            Err(error) => editor.error = Some(error.to_string()),
        }
    }

    pub(in crate::ui) fn finish_import(&mut self, ctx: Option<&Context>) {
        let editor = &mut self.settings_view.import;
        if editor.saving && self.pending_save.is_none() && self.save_at.is_none() {
            editor.saving = false;
        }
        let Some(work) = &editor.work else { return };
        let result = if ctx.is_none() {
            work.recv().ok()
        } else {
            match work.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        editor.work = None;
        match result {
            Some(Ok(import)) => {
                let report = import.apply(&mut self.state);
                if let Some(ctx) = ctx {
                    if report.preferences {
                        chrome::apply_appearance(ctx, &self.state.settings);
                        #[cfg(windows)]
                        chrome::window_theme(ctx, self.state.settings.theme);
                        self.transcript_layout = Default::default();
                        self.markdown = Default::default();
                    }
                    if editor.first_run && report.chats + report.external > 0 {
                        self.history_open = true;
                    }
                    ctx.request_repaint();
                }
                self.settings_view.mcp.refresh_on_open();
                self.settings_view.skills.refresh();
                editor.report = Some(report);
                editor.saving = true;
                self.changed();
                self.save_at = Some(Instant::now());
            }
            Some(Err(error)) => editor.error = Some(error),
            None => editor.error = Some(tr("Импорт прерван.", "Import interrupted.").into()),
        }
    }

    pub(super) fn import_page(&mut self, ui: &mut Ui) {
        let editor = &mut self.settings_view.import;
        let mut close = false;
        let mut start = false;
        ui.spacing_mut().item_spacing.y = 6.0;
        let welcome = editor.first_run && editor.source.is_none();
        heading(
            ui,
            if welcome {
                tr("Добро пожаловать в Aero", "Welcome to Aero")
            } else {
                tr("Импорт из Zed", "Import from Zed")
            },
        );
        if editor.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if editor.saving {
                    tr("Сохраняем историю…", "Saving history…")
                } else {
                    tr("Переносим данные из Zed…", "Importing data from Zed…")
                });
            });
            return;
        }
        if let Some(error) = &editor.error {
            ui.colored_label(red_color(), error);
        }
        let writable = self.store.is_some();
        if let Some(report) = &editor.report {
            if self.storage_error.is_none() {
                summary(ui, report);
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                close = primary(ui, true, tr("К чатам", "Go to chats")).clicked();
                if ui.button(tr("Повторить импорт", "Import again")).clicked() {
                    editor.report = None;
                    editor.discover();
                }
            });
        } else if editor.source.is_some() {
            let valid = ui.scope(|ui| editor.options(ui, writable)).inner;
            ui.horizontal_wrapped(|ui| {
                start = primary(ui, valid, tr("Перенести", "Import")).clicked();
                if editor.first_run {
                    close = ui.button(tr("Пропустить", "Skip")).clicked();
                }
            });
        } else {
            description(
                ui,
                if welcome {
                    tr(
                        "Начните с нового чата или выберите папку данных Zed. Позже это можно сделать в настройках.",
                        "Start a new chat or choose your Zed data folder. You can also import later in Settings.",
                    )
                } else {
                    tr(
                        "Папка данных Zed не найдена. Выберите её вручную.",
                        "Aero couldn’t find your Zed data folder. Choose it manually.",
                    )
                },
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if welcome {
                    close = primary(
                        ui,
                        true,
                        tr("Начать без импорта", "Start without importing"),
                    )
                    .clicked();
                }
                if ui
                    .add_enabled(
                        writable,
                        egui::Button::new(tr("Выбрать папку Zed…", "Choose Zed folder…")),
                    )
                    .clicked()
                {
                    editor.choose_source();
                }
            });
        }
        if let Some(store) = &self.store {
            let archive = store.directory().join("zed");
            if archive.is_dir() {
                section_break(ui);
                if ui
                    .button(tr("Открыть папку с копиями", "Open copies folder"))
                    .clicked()
                    && let Err(error) = markdown::open_project_path(&archive)
                {
                    editor.error = Some(error.to_string());
                }
            }
        }
        if close {
            self.close_settings();
        } else if start {
            self.start_import(ui.ctx());
        }
    }
}
