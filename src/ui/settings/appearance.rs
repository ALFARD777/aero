use super::{
    Aero, CONTROL_HEIGHT, Icon, choices, chrome, description, field, icon, page_header,
    quiet_color, red_color, section_break, section_title, text_color,
};
use crate::{
    locale::{Language, set_language, tr},
    model::{DEFAULT_ACCENT, Settings, Theme},
};
use eframe::egui::{
    self, Align, Align2, Color32, Context, FontFamily, FontId, Frame, Key, Layout, Margin,
    Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
    text::{CCursor, CCursorRange},
    vec2,
};
use std::ops::RangeInclusive;

impl Aero {
    pub(super) fn appearance(&mut self, ui: &mut Ui) {
        let settings = &mut self.state.settings;
        let before = settings.clone();
        ui.spacing_mut().item_spacing.y = 6.0;
        page_header(ui, tr("Внешний вид", "Appearance"), |ui| {
            description(
                ui,
                tr("Изменения применяются сразу", "Changes apply immediately"),
            );
        });
        ui.add_space(4.0);
        themes(ui, settings);
        option_row(
            ui,
            tr("Акцентный цвет", "Accent color"),
            444.0,
            |ui| {
                accents(ui, &mut settings.accent, &mut self.settings_view.accent_hex);
            },
        );
        section_break(ui);
        replies(ui, settings);
        section_break(ui);
        option_row(
            ui,
            tr("Язык интерфейса", "Interface language"),
            216.0,
            |ui| {
                choices(
                    ui,
                    &mut settings.language,
                    &[
                        (Language::Ru, tr("Русский", "Русский")),
                        (Language::En, tr("English", "English")),
                    ],
                );
            },
        );
        option_row(
            ui,
            tr("Заголовок окна", "Title bar"),
            216.0,
            |ui| {
                choices(
                    ui,
                    &mut settings.custom_title,
                    &[
                        (true, tr("Aero", "Aero")),
                        (false, tr("Системный", "System")),
                    ],
                );
            },
        );
        let mut percent = zoom_percent(ui.ctx());
        option_row(
            ui,
            tr("Масштаб интерфейса", "Interface zoom"),
            216.0,
            |ui| {
                zoom_controls(ui, &mut percent);
            },
        );

        let style_changed = settings.theme != before.theme
            || settings.accent != before.accent
            || settings.serif != before.serif
            || settings.reply_size != before.reply_size
            || settings.paragraph_gap != before.paragraph_gap;
        if style_changed {
            chrome::apply_appearance(ui.ctx(), settings);
            #[cfg(windows)]
            if settings.theme != before.theme {
                chrome::window_theme(ui.ctx(), settings.theme);
            }
            self.transcript_layout = Default::default();
            self.markdown = Default::default();
        }
        if settings.language != before.language {
            set_language(settings.language);
        }
        if style_changed
            || settings.language != before.language
            || settings.custom_title != before.custom_title
        {
            ui.ctx().request_repaint();
            self.changed();
        }
        if percent != zoom_percent(ui.ctx()) {
            self.set_settings_zoom(ui.ctx(), percent);
        }
    }

    pub(super) fn settings_zoom_shortcuts(&mut self, ctx: &Context) {
        let current = zoom_percent(ctx);
        let percent = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::Num0) {
                100
            } else if i.consume_key(Modifiers::COMMAND, Key::Plus)
                || i.consume_key(Modifiers::COMMAND, Key::Equals)
            {
                current + 10
            } else if i.consume_key(Modifiers::COMMAND, Key::Minus) {
                current - 10
            } else {
                current
            }
        });
        if percent != current {
            self.set_settings_zoom(ctx, percent);
        }
    }

    fn set_settings_zoom(&mut self, ctx: &Context, percent: i32) {
        let zoom = percent.clamp(80, 150) as f32 / 100.0;
        if zoom == ctx.zoom_factor() && zoom == self.state.settings.zoom {
            return;
        }
        self.state.settings.zoom = zoom;
        ctx.set_zoom_factor(zoom);
        self.changed();
    }
}

fn option_row(ui: &mut Ui, label: &str, width: f32, controls: impl FnOnce(&mut Ui)) {
    if ui.available_width() < width + 174.0 {
        ui.label(label);
        controls(ui);
        return;
    }
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add_space((ui.available_width() - width).max(0.0));
        ui.allocate_ui_with_layout(
            vec2(width, CONTROL_HEIGHT),
            Layout::top_down(Align::Min),
            controls,
        );
    });
}

fn themes(ui: &mut Ui, settings: &mut Settings) {
    let options = [
        (Theme::Dark, tr("Тёплая тёмная", "Warm dark")),
        (Theme::Light, tr("Светлая", "Light")),
        (Theme::Black, tr("OLED-чёрная", "OLED black")),
        (Theme::Graphite, tr("Графит", "Graphite")),
    ];
    let columns = if ui.available_width() >= 556.0 { 4 } else { 2 };
    let preview_height = if ui.ctx().content_rect().height() <= 510.0 {
        48.0
    } else {
        78.0
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for row in options.chunks(columns) {
            ui.columns(columns, |cells| {
                for (ui, &(theme, name)) in cells.iter_mut().zip(row) {
                    let (rect, mut response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), preview_height + 26.0),
                        Sense::click(),
                    );
                    if response.clicked() && settings.theme != theme {
                        settings.theme = theme;
                        response.mark_changed();
                    }
                    let selected = theme == settings.theme;
                    response.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::RadioButton,
                            ui.is_enabled(),
                            selected,
                            name,
                        )
                    });
                    let preview = rect.with_max_y(rect.bottom() - 26.0);
                    miniature(ui, preview, chrome::palette(theme, settings.accent));
                    let stroke = if selected {
                        Stroke::new(2.0_f32, chrome::mint())
                    } else if response.hovered() {
                        Stroke::new(1.5_f32, quiet_color())
                    } else {
                        Stroke::new(1.0_f32, chrome::line_color())
                    };
                    ui.painter()
                        .rect_stroke(preview, 10, stroke, StrokeKind::Inside);
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            preview.expand(2.0),
                            12,
                            (1.0, text_color()),
                            StrokeKind::Outside,
                        );
                    }
                    let center = rect.center_bottom() - vec2(0.0, 12.0);
                    let label = ui.painter().text(
                        center + vec2(if selected { 9.0 } else { 0.0 }, 0.0),
                        Align2::CENTER_CENTER,
                        name,
                        FontId::new(13.5, FontFamily::Name("medium".into())),
                        if selected || response.hovered() {
                            text_color()
                        } else {
                            quiet_color()
                        },
                    );
                    if selected {
                        chrome::glyph(
                            ui,
                            Icon::Check,
                            label.left_center() - vec2(11.0, 0.0),
                            15.0,
                            chrome::mint(),
                        );
                    }
                }
            });
        }
    });
}

fn miniature(ui: &Ui, rect: Rect, colors: chrome::Palette) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    let scale = rect.height() / 78.0;
    let point = |x, y| rect.left_top() + vec2(x, y * scale);
    let bar = |x, y, width, height, color| {
        painter.rect_filled(
            Rect::from_min_size(point(x, y), vec2(width, height * scale)),
            4,
            color,
        );
    };
    let rail = rect.width() * 0.26;
    painter.rect_filled(rect, 10, colors.side);
    chrome::glyph(ui, Icon::Aero, point(12.0, 14.0), 10.0, colors.accent);
    bar(7.0, 26.0, rail - 14.0, 3.0, colors.line);
    bar(
        5.0,
        36.0,
        rail - 10.0,
        10.0,
        colors.well.lerp_to_gamma(colors.accent, 0.16),
    );
    bar(9.0, 40.0, rail - 18.0, 2.0, colors.quiet);
    bar(9.0, 52.0, rail * 0.42, 2.0, colors.line);
    bar(9.0, 61.0, rail * 0.56, 2.0, colors.line);

    let chat = Rect::from_min_max(point(rail, 5.0), point(rect.width() - 5.0, 73.0));
    painter.rect_filled(chat, 6, colors.base);
    let left = rail + 8.0;
    let width = chat.width() - 16.0;
    bar(left + width * 0.51, 13.0, width * 0.49, 10.0, colors.side);
    bar(left, 32.0, width * 0.78, 3.0, colors.quiet);
    bar(left, 40.0, width * 0.52, 3.0, colors.quiet);
    let composer = Rect::from_min_size(point(left, 51.0), vec2(width, 14.0 * scale));
    painter.rect_filled(composer, 5, colors.well);
    painter.rect_stroke(composer, 5, (0.7, colors.line), StrokeKind::Inside);
    let send = composer.right_center() - vec2(8.0, 0.0);
    painter.circle_filled(send, 4.0 * scale, colors.accent);
    chrome::glyph(ui, Icon::Send, send, 6.0 * scale, colors.base);
}

fn reset(ui: &mut Ui, enabled: bool, label: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| icon(ui, Icon::Reset, label, CONTROL_HEIGHT))
        .inner
        .on_disabled_hover_text(label)
        .clicked()
}

fn accents(ui: &mut Ui, accent: &mut [u8; 3], hex: &mut String) {
    let presets = [
        (DEFAULT_ACCENT, tr("Терракота", "Terracotta")),
        ([152, 228, 202], tr("Мята", "Mint")),
        ([125, 190, 255], tr("Небо", "Sky")),
        ([180, 160, 255], tr("Сирень", "Lilac")),
        ([255, 150, 190], tr("Роза", "Rose")),
        ([255, 176, 110], tr("Мандарин", "Tangerine")),
        ([240, 214, 110], tr("Лимон", "Lemon")),
        ([140, 220, 120], tr("Трава", "Grass")),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (rgb, name) in presets {
            let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
            if response.clicked() && *accent != rgb {
                *accent = rgb;
                response.mark_changed();
            }
            let selected = *accent == rgb;
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, name)
            });
            let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            ui.painter().circle_filled(rect.center(), 11.0, color);
            if selected {
                chrome::glyph(ui, Icon::Check, rect.center(), 15.0, Color32::BLACK);
            }
            if selected || response.hovered() || response.has_focus() {
                let ink = if response.has_focus() || selected {
                    text_color()
                } else {
                    quiet_color()
                };
                ui.painter().circle_stroke(rect.center(), 14.0, (1.5, ink));
            }
            response.on_hover_text(name);
        }
        custom_color(ui, accent, hex);
        if reset(
            ui,
            *accent != DEFAULT_ACCENT,
            tr("Сбросить цвет", "Reset color"),
        ) {
            *accent = DEFAULT_ACCENT;
        }
    });
}

fn hex_code([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_accent(input: &str) -> Option<[u8; 3]> {
    let input = input.trim();
    let digits = input.strip_prefix('#').unwrap_or(input);
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

fn custom_color(ui: &mut Ui, accent: &mut [u8; 3], hex: &mut String) {
    let mut color = Color32::from_rgb(accent[0], accent[1], accent[2]);
    let label = tr("Свой цвет", "Custom color");
    let code = hex_code(*accent);
    let button = egui::Button::new((
        egui::Atom::custom(ui.id().with("swatch"), Vec2::splat(14.0)),
        RichText::new(&code).monospace().color(text_color()),
    ))
    .min_size(vec2(116.0, CONTROL_HEIGHT))
    .atom_ui(ui);
    for (_, rect) in button.custom_rects() {
        ui.painter().circle_filled(rect.center(), 7.0, color);
        ui.painter()
            .circle_stroke(rect.center(), 7.0, (1.0, chrome::line_color()));
    }
    let response = button.response.on_hover_text(label);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ColorButton, ui.is_enabled(), label));
    let opening = response.clicked() && !chrome::popup_open(&response);
    if opening {
        *hex = code;
    }
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::LEFT)
        .gap(8.0)
        .width(248.0)
        .show(|ui| {
            let height = ui.ctx().content_rect().height();
            egui::ScrollArea::vertical()
                .max_height(height - 24.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.spacing_mut().interact_size.y = 24.0;
                    ui.spacing_mut().slider_width = (height - 180.0).clamp(128.0, 228.0);
                    let input = field(
                        ui,
                        tr("Свой цвет (HEX)", "Custom color (HEX)"),
                        hex,
                        tr("#EB9773", "#EB9773"),
                    );
                    if opening {
                        input.request_focus();
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), input.id) {
                            state.cursor.set_char_range(Some(CCursorRange::two(
                                CCursor::new(0),
                                CCursor::new(hex.len()),
                            )));
                            state.store(ui.ctx(), input.id);
                        }
                    }
                    if let Some([r, g, b]) = parse_accent(hex) {
                        if input.changed() {
                            color = Color32::from_rgb(r, g, b);
                            *accent = [r, g, b];
                        }
                        if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            ui.close();
                            response.request_focus();
                        }
                    } else {
                        ui.colored_label(red_color(), tr("Формат: #RRGGBB", "Use #RRGGBB"));
                    }
                    if egui::color_picker::color_picker_color32(
                        ui,
                        &mut color,
                        egui::color_picker::Alpha::Opaque,
                    ) {
                        *accent = [color.r(), color.g(), color.b()];
                        *hex = hex_code(*accent);
                    }
                });
        });
}

fn replies(ui: &mut Ui, settings: &mut Settings) {
    let defaults = Settings::default();
    let modified = settings.serif != defaults.serif
        || settings.reply_size != defaults.reply_size
        || settings.paragraph_gap != defaults.paragraph_gap;
    ui.horizontal(|ui| {
        section_title(ui, tr("Ответы агента", "Agent replies"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if reset(
                ui,
                modified,
                tr("Сбросить настройки текста", "Reset reply text"),
            ) {
                settings.serif = defaults.serif;
                settings.reply_size = defaults.reply_size;
                settings.paragraph_gap = defaults.paragraph_gap;
            }
        });
    });
    if ui.available_width() >= 608.0 {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.columns(2, |columns| {
                reply_controls(&mut columns[0], settings);
                let height = columns[0].min_size().y;
                reply_preview(&mut columns[1], settings, height);
            });
        });
    } else {
        reply_controls(ui, settings);
        reply_preview(ui, settings, 0.0);
    }
}

fn reply_controls(ui: &mut Ui, settings: &mut Settings) {
    choices(
        ui,
        &mut settings.serif,
        &[
            (true, tr("С засечками", "Serif")),
            (false, tr("Без засечек", "Sans serif")),
        ],
    );
    reply_slider(
        ui,
        tr("Размер текста", "Text size"),
        &mut settings.reply_size,
        13.0..=24.0,
        0.5,
    );
    reply_slider(
        ui,
        tr("Интервал абзацев", "Paragraph spacing"),
        &mut settings.paragraph_gap,
        4.0..=22.0,
        1.0,
    );
}

fn reply_slider(ui: &mut Ui, title: &str, value: &mut f32, range: RangeInclusive<f32>, step: f64) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let start = ui.cursor().left();
        let label = ui.label(RichText::new(title).size(13.5));
        ui.add_space((start + 136.0 - ui.cursor().left()).max(0.0));
        ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
        ui.spacing_mut().interact_size = vec2(56.0, 24.0);
        ui.spacing_mut().slider_rail_height = 4.0;
        ui.visuals_mut().selection.bg_fill = chrome::mint();
        ui.visuals_mut().widgets.inactive.bg_fill = chrome::line_color();
        ui.add(
            egui::Slider::new(value, range)
                .step_by(step)
                .fixed_decimals(usize::from(step < 1.0))
                .handle_shape(egui::style::HandleShape::Circle)
                .trailing_fill(true),
        )
        .labelled_by(label.id);
    });
}

fn reply_preview(ui: &mut Ui, settings: &Settings, height: f32) {
    let margin = Margin::symmetric(16, 12);
    Frame::new()
        .fill(chrome::well_color())
        .corner_radius(12)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_min_height((height - margin.sum().y).max(0.0));
            ui.spacing_mut().interact_size.y = 18.0;
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                chrome::glyph(ui, Icon::Aero, mark.center(), 15.0, chrome::mint());
                description(ui, tr("Пример ответа", "Reply preview"));
            });
            ui.spacing_mut().item_spacing.y = settings.paragraph_gap;
            for line in [
                tr("Нажмите Ctrl+K.", "Press Ctrl+K."),
                tr(
                    "Введите название чата или команды.",
                    "Type the name of a chat or command.",
                ),
            ] {
                ui.label(
                    RichText::new(line)
                        .font(chrome::reply_font(settings))
                        .color(text_color()),
                );
            }
        });
}

fn zoom_percent(ctx: &Context) -> i32 {
    (ctx.zoom_factor() * 100.0).round() as i32
}

fn zoom_controls(ui: &mut Ui, percent: &mut i32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let minus = tr("Уменьшить масштаб (Ctrl+−)", "Zoom out (Ctrl+−)");
        let plus = tr("Увеличить масштаб (Ctrl++)", "Zoom in (Ctrl++)");
        if ui
            .add_enabled_ui(*percent > 80, |ui| {
                icon(ui, Icon::Minus, minus, CONTROL_HEIGHT)
            })
            .inner
            .clicked()
        {
            *percent -= 10;
        }
        egui::ComboBox::from_id_salt("zoom")
            .width(96.0)
            .selected_text(format!("{percent}%"))
            .show_ui(ui, |ui| {
                for value in (80..=150).step_by(10) {
                    ui.selectable_value(percent, value, format!("{value}%"));
                }
            });
        if ui
            .add_enabled_ui(*percent < 150, |ui| {
                icon(ui, Icon::Add, plus, CONTROL_HEIGHT)
            })
            .inner
            .clicked()
        {
            *percent += 10;
        }
        if reset(
            ui,
            *percent != 100,
            tr("Вернуть 100% (Ctrl+0)", "Reset to 100% (Ctrl+0)"),
        ) {
            *percent = 100;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_input_accepts_rgb_but_not_partial_or_alpha_values() {
        assert_eq!(parse_accent(" #12aBeF "), Some([0x12, 0xab, 0xef]));
        assert_eq!(parse_accent("0000ff"), Some([0, 0, 255]));
        for input in ["#123", "##123456", "#+12345", "ff00ff80", "#12аб"] {
            assert_eq!(parse_accent(input), None);
        }
    }
}
