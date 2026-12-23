use super::chrome::*;
use crate::locale::tr;
use eframe::egui::{self, Context, Event, Key, Ui};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

#[derive(Default)]
pub(super) struct Terminal {
    pub open: bool,
    session: Option<Session>,
    error: Option<String>,
}

struct Session {
    folder: PathBuf,
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    output: mpsc::Receiver<std::io::Result<Vec<u8>>>,
    parser: vt100::Parser,
    report_prefix: usize,
    focus: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
    }
}

impl Session {
    fn start(
        ctx: &Context,
        cwd: &Path,
        size: PtySize,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let pair = native_pty_system().openpty(size)?;
        let mut command = CommandBuilder::new_default_prog();
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        let mut reader = pair.master.try_clone_reader()?;
        let writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(command)?;
        let (tx, output) = mpsc::sync_channel(64);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let mut buffer = [0; 8192];
            loop {
                let data = reader.read(&mut buffer).map(|n| buffer[..n].to_vec());
                let done = !matches!(&data, Ok(bytes) if !bytes.is_empty());
                if tx.send(data).is_err() {
                    break;
                }
                repaint.request_repaint();
                if done {
                    break;
                }
            }
        });
        Ok(Self {
            folder: cwd.to_owned(),
            child,
            master: pair.master,
            writer,
            output,
            parser: vt100::Parser::new(size.rows, size.cols, 2000),
            report_prefix: 0,
            focus: true,
        })
    }

    fn process(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        // ConPTY waits for a cursor report before showing the first prompt.
        const QUERY: &[u8] = b"\x1b[6n";
        let mut start = 0;
        for (index, &byte) in bytes.iter().enumerate() {
            if byte != QUERY[self.report_prefix] {
                self.report_prefix = usize::from(byte == QUERY[0]);
                continue;
            }
            self.report_prefix += 1;
            if self.report_prefix == QUERY.len() {
                self.report_prefix = 0;
                self.parser.process(&bytes[start..=index]);
                start = index + 1;
                let (row, col) = self.parser.screen().cursor_position();
                let report = format!("\x1b[{};{}R", row + 1, col + 1);
                self.writer.write_all(report.as_bytes())?;
                self.writer.flush()?;
            }
        }
        self.parser.process(&bytes[start..]);
        Ok(())
    }

    fn drain(&mut self) -> Result<(), String> {
        for _ in 0..64 {
            let data = match self.output.try_recv() {
                Ok(data) => data,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(tr("Терминал закрыт", "Terminal closed").into());
                }
            };
            let bytes = data.map_err(|e| e.to_string())?;
            if bytes.is_empty() {
                return Err(tr("Терминал закрыт", "Terminal closed").into());
            }
            self.process(&bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn show(&mut self, ui: &mut Ui, size: PtySize) -> Result<(), String> {
        if self.parser.screen().size() != (size.rows, size.cols) {
            self.master.resize(size).map_err(|e| e.to_string())?;
            self.parser.screen_mut().set_size(size.rows, size.cols);
        }
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
        if response.clicked() || std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        if response.hovered() {
            let delta = ui.input(|i| i.raw_scroll_delta.y);
            if delta != 0.0 {
                let offset = self
                    .parser
                    .screen()
                    .scrollback()
                    .saturating_add_signed((delta / 8.0).round() as isize);
                self.parser.screen_mut().set_scrollback(offset);
            }
        }
        if response.has_focus() {
            let mut input = String::new();
            ui.input(|i| {
                for event in &i.events {
                    match event {
                        Event::Text(s) => input.push_str(s),
                        Event::Paste(s) => input.push_str(&s.replace(['\r', '\n', '\x1b'], " ")),
                        Event::Copy => input.push('\x03'),
                        Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } => input.push_str(match key {
                            Key::Enter => "\r",
                            Key::Backspace => "\x7f",
                            Key::Escape => "\x1b",
                            Key::Tab => "\t",
                            Key::ArrowUp => "\x1b[A",
                            Key::ArrowDown => "\x1b[B",
                            Key::ArrowLeft => "\x1b[D",
                            Key::ArrowRight => "\x1b[C",
                            Key::Home => "\x1b[H",
                            Key::End => "\x1b[F",
                            Key::Delete => "\x1b[3~",
                            Key::D if modifiers.ctrl => "\x04",
                            Key::L if modifiers.ctrl => "\x0c",
                            _ => "",
                        }),
                        _ => {}
                    }
                }
            });
            if !input.is_empty() {
                self.parser.screen_mut().set_scrollback(0);
                self.writer
                    .write_all(input.as_bytes())
                    .and_then(|_| self.writer.flush())
                    .map_err(|e| e.to_string())?;
            }
        }
        let screen = self.parser.screen();
        let painter = ui.painter_at(rect);
        let font = egui::FontId::monospace(13.0);
        let cell = ui.fonts_mut(|f| f.glyph_width(&font, 'M'));
        for (i, row) in screen.rows(0, size.cols).enumerate() {
            painter.text(
                rect.min + egui::vec2(0.0, i as f32 * 18.0),
                egui::Align2::LEFT_TOP,
                row,
                font.clone(),
                text_color(),
            );
        }
        if response.has_focus() && screen.scrollback() == 0 && !screen.hide_cursor() {
            let (row, col) = screen.cursor_position();
            let start = rect.min + egui::vec2(col as f32 * cell, row as f32 * 18.0 + 16.0);
            painter.line_segment([start, start + egui::vec2(cell, 0.0)], (2.0, mint()));
        }
        Ok(())
    }
}

#[cfg(all(test, windows))]
#[test]
fn shell_runs_in_the_project_and_streams_output() {
    use std::time::{Duration, Instant};

    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("sample.txt"), "aero-pty-ok").unwrap();
    let size = PtySize {
        rows: 24,
        cols: 100,
        ..Default::default()
    };
    let mut session = Session::start(&Context::default(), root.path(), size).unwrap();
    let mut sent = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !session.parser.screen().contents().contains("aero-pty-ok") {
        let bytes = session
            .output
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|e| panic!("{e}: {:?}", session.parser.screen().contents()))
            .unwrap();
        assert!(!bytes.is_empty());
        session.process(&bytes).unwrap();
        if !sent && !session.parser.screen().contents().is_empty() {
            session.writer.write_all(b"type sample.txt\r").unwrap();
            session.writer.flush().unwrap();
            sent = true;
        }
    }
}

impl Terminal {
    pub fn panel(&mut self, ctx: &Context, folder: Option<&Path>) {
        if let Some(session) = &mut self.session
            && let Err(error) = session.drain()
        {
            self.error = Some(error);
            self.session = None;
        }
        if !self.open {
            return;
        }
        egui::TopBottomPanel::bottom("project-terminal")
            .resizable(true)
            .default_height(210.0)
            .height_range(105.0..=(ctx.available_rect().height() * 0.45).max(105.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if icon(
                        ui,
                        Icon::Close,
                        tr("Скрыть терминал", "Hide terminal"),
                        28.0,
                    )
                    .clicked()
                    {
                        self.open = false;
                    }
                    if icon(ui, Icon::Stop, tr("Завершить сеанс", "End session"), 28.0).clicked()
                    {
                        *self = Self::default();
                    }
                    ui.label(semibold(tr("Терминал", "Terminal")));
                    if let Some(session) = &self.session {
                        ui.add(egui::Label::new(session.folder.display().to_string()).truncate());
                    }
                });
                if !self.open {
                    return;
                }
                let cell = ui.fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(13.0), 'M'));
                let size = PtySize {
                    rows: (ui.available_height() / 18.0).max(2.0) as u16,
                    cols: (ui.available_width() / cell).max(10.0) as u16,
                    ..Default::default()
                };
                if let Some(error) = &self.error {
                    ui.colored_label(red_color(), error);
                    if ui.button(tr("Перезапустить", "Restart")).clicked() {
                        self.error = None;
                    }
                    return;
                }
                if self.session.is_none() {
                    let Some(cwd) = folder else {
                        ui.label(tr("Откройте папку проекта", "Open a project folder"));
                        return;
                    };
                    match Session::start(ctx, cwd, size) {
                        Ok(session) => self.session = Some(session),
                        Err(error) => {
                            self.error = Some(error.to_string());
                            ctx.request_repaint();
                        }
                    }
                }
                if let Some(session) = &mut self.session {
                    if Some(session.folder.as_path()) != folder {
                        ui.label(tr(
                            "Терминал другого проекта. Вернитесь в него или завершите сеанс.",
                            "Terminal belongs to another project. Switch back or end the session.",
                        ));
                    } else if let Err(error) = session.show(ui, size) {
                        self.error = Some(error);
                        self.session = None;
                        ctx.request_repaint();
                    }
                }
            });
    }
}
