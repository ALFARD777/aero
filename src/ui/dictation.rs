#[cfg(windows)]
mod worker;

use super::{Aero, Runtime, chrome::*};
use crate::locale::tr;
use eframe::egui::{
    self, Align, Context, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, Ui, vec2,
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Dictation {
    target: Option<Uuid>,
    recording: Option<Recording>,
    error: Option<String>,
}

struct Recording {
    finish: mpsc::Sender<()>,
    events: mpsc::Receiver<Event>,
    phase: Phase,
    preview: String,
    levels: [f32; 128],
}

enum Phase {
    Preparing,
    Downloading(u8),
    Listening(Instant),
    Finishing,
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Event {
    Phase(Phase),
    Level(f32),
    Preview(String),
    Finished(Result<String, String>),
}

impl Dictation {
    pub(super) fn bind(&mut self, target: Option<Uuid>) {
        if self.target != target {
            self.cancel();
            self.target = target;
        }
    }

    pub(super) fn active(&self) -> bool {
        self.recording.is_some()
    }

    pub(super) fn cancel(&mut self) {
        // Disconnect both channels: the microphone stops and no late result can reach another draft.
        self.recording = None;
        self.error = None;
    }

    pub(super) fn submit_button(
        &mut self,
        ui: &mut Ui,
        empty: bool,
        enabled: bool,
        label: &str,
    ) -> bool {
        if !cfg!(windows) || !empty {
            self.error = None;
            return primary_button(ui, Icon::Send, enabled, label).clicked();
        }
        if primary_button(
            ui,
            Icon::Mic,
            true,
            tr(
                "Голосовой ввод · TinyASR распознаёт речь на этом устройстве",
                "Dictate · TinyASR recognizes speech on this device",
            ),
        )
        .clicked()
        {
            #[cfg(windows)]
            self.start(ui.ctx());
        }
        false
    }

    #[cfg(windows)]
    fn start(&mut self, ctx: &Context) {
        let (finish, stop) = mpsc::channel();
        let (send, events) = mpsc::channel();
        self.error = None;
        match worker::start(ctx.clone(), send, stop) {
            Ok(()) => self.recording = Some(Recording::new(finish, events)),
            Err(error) => {
                self.error = Some(format!(
                    "{}\n{error}",
                    tr("Не удалось начать диктовку.", "Could not start dictation.")
                ))
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn show_error(&mut self, ui: &mut Ui) {
        let Some(error) = &self.error else { return };
        let close = ui
            .allocate_ui_with_layout(
                vec2(ui.available_width(), CONTROL_HEIGHT),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let close = icon(ui, Icon::Close, tr("Закрыть", "Dismiss"), 28.0).clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add_space(8.0);
                        let message = error.lines().next().unwrap_or(error);
                        ui.add(
                            egui::Label::new(RichText::new(message).small().color(red_color()))
                                .wrap(),
                        )
                        .on_hover_text(error);
                    });
                    close
                },
            )
            .inner;
        if close {
            self.error = None;
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        height: f32,
        runtime: Option<&mut Runtime>,
        focus: &mut bool,
    ) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let hint = match recording.phase {
            Phase::Preparing => tr("Подготовка TinyASR…", "Preparing TinyASR…"),
            Phase::Downloading(_) => tr(
                "Загружаем TinyASR (34 МиБ). Запись начнётся после загрузки.",
                "Downloading TinyASR (34 MiB). Recording starts after the download.",
            ),
            Phase::Listening(_) => tr("Говорите…", "Start speaking…"),
            Phase::Finishing => tr("Распознаём речь…", "Transcribing…"),
        };
        egui::ScrollArea::vertical()
            .id_salt("dictation-preview")
            .stick_to_bottom(true)
            .max_height(height)
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(8, 8))
                    .show(ui, |ui| {
                        ui.set_min_height(2.0 * ui.text_style_height(&egui::TextStyle::Body));
                        let text = if recording.preview.is_empty() {
                            RichText::new(hint).color(quiet_color())
                        } else {
                            RichText::new(&recording.preview).color(text_color())
                        };
                        ui.add(egui::Label::new(text).wrap().selectable(false));
                    });
            });
        let mut cancel = false;
        let mut finish = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(runtime) = runtime.filter(|runtime| runtime.prompt_in_flight()) {
                runtime.stop_button(ui);
                if ui.available_width() > 226.0 {
                    ui.label(
                        RichText::new(tr("Агент", "Agent"))
                            .small()
                            .color(quiet_color()),
                    );
                }
                ui.separator();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let listening = matches!(recording.phase, Phase::Listening(_));
                let label = if listening {
                    tr(
                        "Завершить и вставить текст (Enter)",
                        "Finish and insert text (Enter)",
                    )
                } else {
                    hint
                };
                finish = primary_button(ui, Icon::Check, listening, label).clicked()
                    || (listening
                        && !ui.ctx().wants_keyboard_input()
                        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)));
                cancel = icon(
                    ui,
                    Icon::Close,
                    tr("Отменить диктовку (Esc)", "Cancel dictation (Esc)"),
                    PRIMARY_HEIGHT,
                )
                .clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    recording.status(ui, hint)
                });
            });
        });
        if cancel {
            self.cancel();
            *focus = true;
            ui.ctx().request_repaint();
        } else if finish {
            recording.finish();
            ui.ctx().request_repaint();
        }
    }
}

fn level_meter(ui: &mut Ui, levels: &[f32]) {
    if ui.style().animation_time == 0.0 {
        ui.add(egui::Label::new(tr("Идёт запись", "Recording")).truncate());
        return;
    }
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    for (i, level) in levels.iter().take((width / 5.0) as usize).enumerate() {
        let center = egui::pos2(rect.right() - 2.5 - i as f32 * 5.0, rect.center().y);
        let bar = egui::Rect::from_center_size(center, vec2(2.5, 3.0 + level * 21.0));
        ui.painter().rect_filled(
            bar,
            2,
            line_color().lerp_to_gamma(mint(), (level * 2.0).min(1.0)),
        );
    }
}

impl Recording {
    #[cfg(windows)]
    fn new(finish: mpsc::Sender<()>, events: mpsc::Receiver<Event>) -> Self {
        Self {
            finish,
            events,
            phase: Phase::Preparing,
            preview: String::new(),
            levels: [0.0; 128],
        }
    }

    fn status(&self, ui: &mut Ui, hint: &str) {
        ui.add_space(8.0);
        match self.phase {
            Phase::Listening(start) => {
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, red_color());
                let sec = start.elapsed().as_secs();
                ui.monospace(format!("{}:{:02}", sec / 60, sec % 60));
                level_meter(ui, &self.levels);
            }
            Phase::Downloading(percent) => {
                ui.monospace(format!("{percent}%"));
                ui.add(
                    egui::ProgressBar::new(percent as f32 / 100.0)
                        .desired_width(ui.available_width().max(0.0))
                        .desired_height(4.0)
                        .fill(mint()),
                );
            }
            Phase::Preparing | Phase::Finishing => {
                if ui.style().animation_time > 0.0 {
                    ui.add(egui::Spinner::new().size(15.0).color(mint()));
                }
                let label = if self.preview.is_empty() {
                    tr("На этом устройстве", "On this device")
                } else {
                    hint
                };
                ui.add(
                    egui::Label::new(RichText::new(label).small().color(quiet_color())).truncate(),
                );
            }
        }
    }

    fn finish(&mut self) {
        if matches!(self.phase, Phase::Listening(_)) {
            self.phase = Phase::Finishing;
            // If the worker already exited, poll will pick up its error.
            let _ = self.finish.send(());
        }
    }

    fn poll(&mut self, ctx: &Context) -> Option<Result<String, String>> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Phase(phase)) => self.phase = phase,
                Ok(Event::Level(level)) => {
                    self.levels.rotate_right(1);
                    self.levels[0] = level;
                }
                Ok(Event::Preview(text)) => self.preview = text,
                Ok(Event::Finished(result)) => return Some(result),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(500));
                    return None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Some(Err(tr(
                        "Диктовка прервалась. Попробуйте ещё раз.",
                        "Dictation stopped unexpectedly. Try again.",
                    )
                    .into()));
                }
            }
            ctx.request_repaint();
        }
    }
}

impl Aero {
    pub(super) fn poll_dictation(&mut self, ctx: &Context) {
        self.dictation.bind(self.state.selected);
        if self.settings_view.open
            || self.dialog.is_some()
            || self.desktop.palette
            || self.desktop.find
        {
            self.dictation.cancel();
            return;
        }
        let Some(recording) = &mut self.dictation.recording else {
            return;
        };
        if !ctx.input(|input| input.focused) {
            if matches!(recording.phase, Phase::Preparing | Phase::Downloading(_)) {
                self.dictation.cancel();
                return;
            }
            recording.finish();
        }
        if let Some(result) = recording.poll(ctx) {
            self.dictation.recording = None;
            match result {
                Ok(text) => self.fill_composer(text),
                Err(error) => {
                    self.dictation.error = Some(error);
                    self.focus_input = true;
                }
            }
            ctx.request_repaint();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::model::{self, Chat, Project};
    use lucide_icons::Icon as Lucide;

    fn render(ctx: &Context, app: &mut Aero, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(390.0, 560.0),
                )),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| app.conversation(ui));
                app.poll_dictation(ctx);
            },
        )
    }

    fn visible(output: &egui::FullOutput, icon: Lucide) -> bool {
        let glyph = char::from(icon).to_string();
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == glyph))
    }

    fn key(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Modifiers::NONE,
        }
    }

    fn listen(app: &mut Aero) -> (mpsc::Sender<Event>, mpsc::Receiver<()>) {
        let (finish, stop) = mpsc::channel();
        let (send, events) = mpsc::channel();
        app.dictation.recording = Some(Recording::new(finish, events));
        send.send(Event::Phase(Phase::Listening(Instant::now())))
            .unwrap();
        (send, stop)
    }

    #[test]
    fn start_screen_switches_between_microphone_and_send_and_discards_cancelled_speech() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        app.start_message = "  ".into();
        let empty = render(&ctx, &mut app, vec![]);
        assert!(visible(&empty, Lucide::Mic));
        assert!(!visible(&empty, Lucide::ArrowUp));
        let (send, stop) = listen(&mut app);
        render(&ctx, &mut app, vec![]);
        send.send(Event::Finished(Ok("Cancelled".into()))).unwrap();
        render(&ctx, &mut app, vec![key(Key::Escape)]);
        assert_eq!(stop.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert_eq!(app.start_message, "  ");
        let typed = render(&ctx, &mut app, vec![egui::Event::Text("Hello".into())]);
        assert!(visible(&typed, Lucide::ArrowUp));
        assert!(!visible(&typed, Lucide::Mic));
    }

    #[test]
    fn losing_focus_stops_dictation_and_leaves_an_editable_start_message() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let (send, stop) = listen(&mut app);
        render(&ctx, &mut app, vec![]);
        let listening = render(&ctx, &mut app, vec![]);
        assert!(visible(&listening, Lucide::Check));
        assert!(!listening.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == tr("Объяснить код", "Explain code"))
        }));
        let _ = ctx.run(
            egui::RawInput {
                focused: false,
                ..Default::default()
            },
            |ctx| app.poll_dictation(ctx),
        );
        assert!(stop.try_recv().is_ok());
        send.send(Event::Finished(Ok("Объясни код".into())))
            .unwrap();
        render(&ctx, &mut app, vec![]);
        assert!(visible(&render(&ctx, &mut app, vec![]), Lucide::ArrowUp));
        render(&ctx, &mut app, vec![egui::Event::Text("!".into())]);
        assert_eq!(app.start_message, "Объясни код!");
        assert!(app.state.selected.is_none());
    }

    #[test]
    fn accepting_dictation_edits_only_the_current_draft_and_keeps_the_agent_running() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let chat = Chat::new(model::presets()[3].clone());
        let id = chat.id;
        app.state.standalone = Some(Project {
            id: Uuid::new_v4(),
            path: ".".into(),
            collapsed: false,
            last_chat: Some(id),
            chats: vec![chat],
        });
        app.state.selected = Some(id);
        app.runtime.entry(id).or_default().running = true;
        assert!(visible(&render(&ctx, &mut app, vec![]), Lucide::Mic));
        let (send, stop) = listen(&mut app);
        send.send(Event::Preview("Объясни".into())).unwrap();
        render(&ctx, &mut app, vec![]);
        let live = render(&ctx, &mut app, vec![key(Key::Enter)]);
        assert!(visible(&live, Lucide::Check));
        assert!(visible(&live, Lucide::Square));
        assert!(stop.try_recv().is_ok());
        assert!(app.chat_mut(id).unwrap().draft.is_empty());
        send.send(Event::Finished(Ok("Объясни код".into())))
            .unwrap();
        render(&ctx, &mut app, vec![]);
        assert!(visible(&render(&ctx, &mut app, vec![]), Lucide::ArrowUp));
        render(&ctx, &mut app, vec![egui::Event::Text("!".into())]);
        assert_eq!(app.chat_mut(id).unwrap().draft.text, "Объясни код!");
        assert!(app.runtime[&id].running && app.runtime[&id].queued_prompts.is_empty());
    }

    #[test]
    fn switching_composers_disconnects_the_microphone_before_a_late_result() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, Default::default(), None, None);
        let (send, stop) = listen(&mut app);
        app.state.selected = Some(Uuid::new_v4());
        app.poll_dictation(&ctx);
        assert_eq!(stop.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(send.send(Event::Finished(Ok("Old draft".into()))).is_err());
        assert!(app.drafts.is_empty());
    }
}
