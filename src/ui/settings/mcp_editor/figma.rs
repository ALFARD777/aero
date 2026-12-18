use crate::{
    locale::tr,
    model::{COPILOT_PACKAGE, Store},
    process,
};
use eframe::egui::{self, Ui};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

const PLUGIN: &str = "figma@awesome-copilot";
const CREATE_NO_WINDOW: u32 = 0x08000000;
const CREATE_NEW_CONSOLE: u32 = 0x00000010;

#[derive(Default)]
pub(super) struct Setup {
    pending: Option<Receiver<Result<(), String>>>,
    result: Option<Result<(), String>>,
}

impl Setup {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        if let Some(pending) = &self.pending {
            let result = match pending.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(tr(
                    "Подключение Figma было прервано.",
                    "Figma setup was interrupted.",
                )
                .into())),
            };
            if let Some(result) = result {
                self.pending = None;
                self.result = Some(result);
            }
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(super::semibold("Figma · GitHub Copilot"));
            if ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::Button::new(tr("Подключить Figma", "Connect Figma")),
                )
                .clicked()
            {
                self.result = None;
                let (send, receive) = mpsc::channel();
                let ctx = ui.ctx().clone();
                match thread::Builder::new().spawn(move || {
                    let _ = send.send(connect());
                    ctx.request_repaint();
                }) {
                    Ok(_) => self.pending = Some(receive),
                    Err(error) => self.result = Some(Err(setup_error(error))),
                }
            }
        });
        if self.pending.is_some() {
            super::description(
                ui,
                tr("Настраиваем плагин Copilot…", "Setting up the Copilot plugin…"),
            );
        } else if let Some(result) = &self.result {
            match result {
                Ok(()) => super::description(
                    ui,
                    tr(
                        "Вход: /mcp auth figma в окне Copilot",
                        "Sign-in: /mcp auth figma in the Copilot window",
                    ),
                ),
                Err(error) => {
                    ui.colored_label(super::RED, error);
                }
            }
        }
    }
}

fn copilot() -> io::Result<Command> {
    let mut command = process::command("npx")?;
    let dir = Store::data_dir()?.join("copilot-setup");
    fs::create_dir_all(&dir)?;
    command.current_dir(dir).args(["--yes", COPILOT_PACKAGE]);
    Ok(command)
}

fn setup_error(error: impl std::fmt::Display) -> String {
    format!(
        "{}: {error}",
        tr("Не удалось настроить Figma", "Could not set up Figma")
    )
}

fn connect() -> Result<(), String> {
    let output = copilot()
        .and_then(|mut command| {
            command
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .args(["plugin", "install", PLUGIN])
                .output()
        })
        .map_err(setup_error)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(line) = stderr
            .lines()
            .chain(stdout.lines())
            .find(|line| !line.trim().is_empty())
        {
            return Err(setup_error(line.trim()));
        }
        return Err(setup_error(output.status));
    }
    copilot()
        .and_then(|mut command| command.creation_flags(CREATE_NEW_CONSOLE).spawn())
        .map_err(|error| {
            format!(
                "{}: {error}",
                tr("Не удалось открыть Copilot", "Could not open Copilot")
            )
        })?;
    Ok(())
}
