use super::{Aero, Command};
use crate::locale::tr;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use eframe::egui::{
    self, Align, Color32, Context, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

pub const BASE: Color32 = Color32::from_rgb(22, 24, 29);
pub const SIDE: Color32 = Color32::from_rgb(27, 30, 36);
pub const WELL: Color32 = Color32::from_rgb(31, 35, 42);
pub const LINE: Color32 = Color32::from_rgb(50, 56, 65);
pub const TEXT: Color32 = Color32::from_rgb(229, 234, 238);
pub const QUIET: Color32 = Color32::from_rgb(156, 168, 180);
pub const RED: Color32 = Color32::from_rgb(247, 156, 153);

pub const DEFAULT_ACCENT: [u8; 3] = [152, 228, 202];
pub const CONTROL_HEIGHT: f32 = 36.0;
pub const PRIMARY_HEIGHT: f32 = 40.0;
pub const TEXT_FIELD_MARGIN: Margin = Margin::symmetric(8, 8);
const SIDEBAR_ICON_SIZE: f32 = 32.0;

static ACCENT: AtomicU32 = AtomicU32::new(0x98E4CA);

pub fn set_accent(rgb: [u8; 3]) {
    ACCENT.store(
        u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]),
        Ordering::Relaxed,
    );
}

pub fn mint() -> Color32 {
    let [_, r, g, b] = ACCENT.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

pub fn active() -> Color32 {
    WELL.lerp_to_gamma(mint(), 0.11)
}

pub fn semibold(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name("semibold".into()))
}

pub fn fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 4] = [
        (
            "inter",
            include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            "inter-medium",
            include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            "inter-semibold",
            include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            "jetbrains-mono",
            include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
        ),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "jetbrains-mono".into());
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, face) in [("medium", "inter-medium"), ("semibold", "inter-semibold")] {
        let mut chain = vec![face.to_owned()];
        chain.extend(fallback.iter().cloned());
        fonts
            .families
            .insert(FontFamily::Name(family.into()), chain);
    }
    ctx.set_fonts(fonts);
}

pub fn theme(ctx: &Context) {
    ctx.set_theme(egui::Theme::Dark);
    let (mint, active) = (mint(), active());
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.override_text_color = None;
    style.visuals.panel_fill = BASE;
    style.visuals.window_fill = SIDE;
    style.visuals.extreme_bg_color = BASE;
    style.visuals.faint_bg_color = WELL;
    style.visuals.code_bg_color = WELL;
    style.visuals.hyperlink_color = mint;
    style.visuals.error_fg_color = RED;
    style.visuals.selection.bg_fill = mint.gamma_multiply(0.35);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, mint);
    style.visuals.text_cursor.stroke = Stroke::new(1.5_f32, mint);
    style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.window_corner_radius = 14.into();
    style.visuals.menu_corner_radius = 10.into();
    style.visuals.window_shadow = egui::Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    style.visuals.popup_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    for widget in [
        &mut style.visuals.widgets.noninteractive,
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.bg_fill = WELL;
        widget.weak_bg_fill = WELL;
        widget.bg_stroke = Stroke::new(1.0_f32, LINE);
        widget.fg_stroke = Stroke::new(1.0_f32, TEXT);
        widget.corner_radius = 8.into();
    }
    style.visuals.widgets.hovered.weak_bg_fill = active;
    style.visuals.widgets.hovered.bg_fill = active;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, mint.gamma_multiply(0.55));
    style.visuals.widgets.active.weak_bg_fill = active;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, mint);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, QUIET);
    // Strong text (markdown bold) reads from the active widget stroke.
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 8.0);
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.spacing.window_margin = Margin::same(18);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    let styles = [
        (
            egui::TextStyle::Heading,
            FontId::new(20.0, FontFamily::Name("semibold".into())),
        ),
        (egui::TextStyle::Body, FontId::proportional(14.5)),
        (
            egui::TextStyle::Button,
            FontId::new(13.5, FontFamily::Name("medium".into())),
        ),
        (egui::TextStyle::Small, FontId::proportional(12.0)),
        (egui::TextStyle::Monospace, FontId::monospace(13.0)),
    ];
    style.text_styles.extend(styles);
    ctx.set_style(style);
}

pub fn text_field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .margin(TEXT_FIELD_MARGIN)
        .min_size(vec2(0.0, CONTROL_HEIGHT))
        .vertical_align(Align::Center)
}

pub(super) fn update_hover_cursor(ctx: &Context) {
    if ctx.output(|output| output.cursor_icon) != egui::CursorIcon::Default {
        return;
    }

    let hovered = ctx.interaction_snapshot(|snapshot| snapshot.hovered.clone());
    if hovered.iter().any(|&id| {
        ctx.read_response(id).is_some_and(|response| {
            response.hovered()
                && response.sense.senses_click()
                // egui also registers area backgrounds for click-to-front.
                && id != response.layer_id.id.with("move")
        })
    }) {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Connect,
    Attach,
    Aero,
    Add,
    Open,
    Search,
    Settings,
    Folder,
    Archive,
    History,
    Down,
    Right,
    Sidebar,
    Branches,
    Refresh,
    Close,
    Edit,
    Send,
    Stop,
    Flame,
    Copy,
    Check,
    Activity,
    Minus,
}

pub fn icon(ui: &mut Ui, kind: Icon, label: &str, size: f32) -> Response {
    icon_button(ui, kind, label, size, None)
}

pub fn icon_toggle(ui: &mut Ui, kind: Icon, label: &str, size: f32, selected: bool) -> Response {
    icon_button(ui, kind, label, size, Some(selected))
}

fn icon_button(
    ui: &mut Ui,
    kind: Icon,
    label: &str,
    size: f32,
    selected: Option<bool>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| match selected {
        Some(selected) => {
            WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), selected, label)
        }
        None => WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label),
    });
    let lit = (response.hovered() || response.has_focus()) && ui.is_enabled();
    let t = ui.ctx().animate_bool_responsive(response.id, lit);
    let selected = selected == Some(true);
    if selected || t > 0.0 {
        let opacity = if selected { 1.0 } else { t };
        ui.painter()
            .rect_filled(rect, 8, active().gamma_multiply(opacity));
    }
    if selected && response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8,
            Stroke::new(1.0_f32, mint()),
            egui::StrokeKind::Inside,
        );
    }
    let color = if selected {
        mint()
    } else {
        QUIET.lerp_to_gamma(TEXT, t)
    };
    glyph(ui, kind, rect.center(), 15.0, color);
    let response = response.on_hover_text(label);
    if ui.is_enabled() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn glyph(ui: &Ui, kind: Icon, center: Pos2, size: f32, color: Color32) {
    paint_glyph(ui.painter(), kind, center, size, color);
}

pub(super) fn disclosure_chevron(ui: &mut Ui, openness: f32, response: &Response) {
    paint_chevron(
        ui.painter(),
        response.rect.center(),
        12.0,
        ui.style().interact(response).text_color(),
        openness,
    );
}

fn paint_chevron(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, openness: f32) {
    let rotation = egui::emath::Rot2::from_angle((openness - 1.0) * std::f32::consts::FRAC_PI_2);
    let points = [vec2(-4.5, -2.1), vec2(0.0, 2.2), vec2(4.5, -2.1)]
        .into_iter()
        .map(|point| center + rotation * point * (size / 16.0))
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.35_f32, color)));
}

pub fn paint_glyph(painter: &egui::Painter, kind: Icon, center: Pos2, size: f32, color: Color32) {
    let p = |x, y| center + vec2(x, y) * (size / 16.0);
    let pen = Stroke::new(1.35_f32, color);
    let line = |points: &[(f32, f32)]| {
        painter.add(Shape::line(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            pen,
        ));
    };
    match kind {
        Icon::Connect => {
            line(&[
                (-3.5, -6.0),
                (-3.5, -2.2),
                (-5.5, -2.2),
                (-5.5, 0.8),
                (-2.2, 4.0),
                (2.2, 4.0),
                (5.5, 0.8),
                (5.5, -2.2),
                (3.5, -2.2),
                (3.5, -6.0),
            ]);
            line(&[(-3.5, -2.2), (3.5, -2.2)]);
            line(&[(0.0, 4.0), (0.0, 7.1)]);
        }
        Icon::Attach => {
            line(&[
                (-3.7, 0.6),
                (2.1, -5.2),
                (5.1, -5.2),
                (6.5, -3.5),
                (6.2, -1.3),
                (-0.6, 5.5),
                (-3.4, 5.7),
                (-5.7, 3.7),
                (-5.8, 1.6),
                (0.1, -4.3),
            ]);
        }
        Icon::Aero => {
            painter.add(Shape::convex_polygon(
                vec![p(-7.7, 5.2), p(-0.7, -6.5), p(3.2, -6.5), p(-3.6, 5.2)],
                color,
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![p(0.0, 5.2), p(4.8, -3.2), p(8.0, 5.2)],
                color.gamma_multiply(0.65),
                Stroke::NONE,
            ));
        }
        Icon::Add => {
            line(&[(-5.0, 0.0), (5.0, 0.0)]);
            line(&[(0.0, -5.0), (0.0, 5.0)]);
        }
        Icon::Open | Icon::Folder => {
            line(&[
                (-7.0, 5.5),
                (-7.0, -4.7),
                (-2.0, -4.7),
                (0.0, -2.5),
                (7.0, -2.5),
                (7.0, 5.5),
                (-7.0, 5.5),
            ]);
            if matches!(kind, Icon::Open) {
                line(&[(-7.0, 5.5), (-4.0, 0.5), (8.0, 0.5), (7.0, 5.5)]);
            }
        }
        Icon::Search => {
            painter.circle_stroke(p(-1.7, -1.7), size * 0.26, pen);
            line(&[(1.5, 1.5), (6.0, 6.0)]);
        }
        Icon::Archive => {
            painter.rect_stroke(
                Rect::from_min_max(p(-7.0, -6.0), p(7.0, -2.0)),
                1,
                pen,
                egui::StrokeKind::Inside,
            );
            line(&[(-5.5, -2.0), (-5.5, 6.0), (5.5, 6.0), (5.5, -2.0)]);
            line(&[(-2.0, 1.0), (2.0, 1.0)]);
        }
        Icon::History => {
            painter.circle_stroke(center, size * 0.4, pen);
            line(&[(0.0, -3.4), (0.0, 0.0), (2.7, 1.7)]);
        }
        Icon::Settings => {
            for (y, x) in [(-5.0, -2.6), (0.0, 2.5), (5.0, -0.6)] {
                line(&[(-6.5, y), (6.5, y)]);
                painter.circle_filled(p(x, y), 2.05, color);
            }
        }
        Icon::Down => paint_chevron(painter, center, size, color, 1.0),
        Icon::Right => paint_chevron(painter, center, size, color, 0.0),
        Icon::Branches => {
            line(&[(-5.0, -4.0), (-5.0, 4.5), (1.0, 4.5)]);
            line(&[(-5.0, 0.0), (1.0, -0.5)]);
            for (x, y) in [(-5.0, -5.5), (3.4, -0.5), (3.4, 4.5)] {
                painter.circle_stroke(p(x, y), size * 0.11, pen);
            }
        }
        Icon::Refresh => {
            line(&[
                (5.5, -2.0),
                (3.4, -5.2),
                (0.0, -6.2),
                (-4.2, -4.5),
                (-6.1, -0.5),
                (-4.8, 3.8),
                (-1.0, 6.0),
                (3.3, 5.2),
                (5.7, 2.6),
            ]);
            line(&[(5.5, -6.3), (5.5, -2.0), (1.2, -2.0)]);
        }
        Icon::Sidebar => {
            painter.rect_stroke(
                Rect::from_min_max(p(-6.8, -5.2), p(6.8, 5.2)),
                2,
                pen,
                egui::StrokeKind::Inside,
            );
            line(&[(-2.0, -5.0), (-2.0, 5.0)]);
        }
        Icon::Close => {
            line(&[(-4.0, -4.0), (4.0, 4.0)]);
            line(&[(4.0, -4.0), (-4.0, 4.0)]);
        }
        Icon::Edit => {
            line(&[
                (-5.0, 5.0),
                (-4.0, 1.0),
                (2.8, -5.8),
                (5.8, -2.8),
                (-1.0, 4.0),
                (-5.0, 5.0),
            ]);
            line(&[(1.0, -4.0), (4.0, -1.0)]);
        }
        Icon::Send => {
            line(&[(0.0, 5.5), (0.0, -5.5)]);
            line(&[(-4.8, -0.5), (0.0, -5.5), (4.8, -0.5)]);
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_min_max(p(-4.5, -4.5), p(4.5, 4.5)), 1, color);
        }
        Icon::Flame => {
            painter.add(Shape::closed_line(
                [
                    (0.2, -7.0),
                    (3.4, -3.4),
                    (5.0, -0.5),
                    (5.4, 2.0),
                    (4.7, 4.3),
                    (2.8, 6.1),
                    (0.0, 6.8),
                    (-2.8, 6.1),
                    (-4.7, 4.3),
                    (-5.4, 2.0),
                    (-4.8, -0.5),
                    (-3.4, -2.7),
                    (-2.2, -0.4),
                    (-0.6, -2.3),
                    (0.1, -4.6),
                ]
                .into_iter()
                .map(|(x, y)| p(x, y))
                .collect(),
                pen,
            ));
        }
        Icon::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(p(-2.4, -2.4), p(5.6, 5.6)),
                1,
                pen,
                egui::StrokeKind::Inside,
            );
            line(&[(-0.8, -5.6), (-5.6, -5.6), (-5.6, 0.8)]);
        }
        Icon::Check => {
            line(&[(-5.0, 0.0), (-1.6, 3.5), (5.0, -3.5)]);
        }
        Icon::Activity => {
            line(&[
                (-6.0, 0.0),
                (-3.5, 0.0),
                (-1.0, -4.5),
                (1.0, 4.5),
                (3.5, 0.0),
                (6.0, 0.0),
            ]);
        }
        Icon::Minus => {
            line(&[(-4.5, 0.0), (4.5, 0.0)]);
        }
    }
}

fn row(
    ui: &mut Ui,
    name: &str,
    kind: Option<Icon>,
    selected: bool,
    inset: f32,
    width: f32,
    indicators: RowIndicators,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
    let status = indicators.status();
    response.widget_info(|| {
        let label = if matches!(kind, Some(Icon::History)) {
            tr("История", "History").into()
        } else {
            let mut label = name.to_owned();
            if let Some(status) = status {
                label.push_str(" · ");
                label.push_str(status.label());
            }
            label
        };
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    let lit = response.hovered() || response.has_focus();
    let t = ui.ctx().animate_bool_responsive(response.id, lit);
    if selected {
        ui.painter().rect_filled(rect, 8, active());
    } else if t > 0.0 {
        ui.painter()
            .rect_filled(rect, 8, active().gamma_multiply(0.55 * t));
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            8,
            Stroke::new(1.0_f32, mint()),
            egui::StrokeKind::Inside,
        );
    }
    let mut text_left = rect.left() + inset + 11.0;
    if let Some(kind) = kind {
        glyph(
            ui,
            kind,
            pos2(rect.left() + inset + 15.0, rect.center().y),
            13.0,
            if selected { mint() } else { QUIET },
        );
        text_left = rect.left() + inset + 30.0;
    }
    let color = if selected {
        TEXT
    } else {
        QUIET.lerp_to_gamma(TEXT, t)
    };
    let family = if selected {
        FontFamily::Name("medium".into())
    } else {
        FontFamily::Proportional
    };
    let reserved = if status.is_some() { 26.0 } else { 10.0 };
    let text = egui::WidgetText::from(RichText::new(name).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.right() - text_left - reserved).max(1.0),
        FontId::new(13.5, family),
    );
    let top = rect.center().y - text.size().y / 2.0;
    ui.painter().galley(pos2(text_left, top), text, QUIET);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if let Some(status) = status {
        status.paint(ui, pos2(rect.right() - 12.0, rect.center().y));
        response.on_hover_text(status.label())
    } else {
        response
    }
}

#[derive(Default)]
struct RowIndicators {
    activity: Option<RowStatus>,
    unread: bool,
}

impl RowIndicators {
    fn status(&self) -> Option<RowStatus> {
        self.activity.or(self.unread.then_some(RowStatus::Unread))
    }
}

#[derive(Clone, Copy)]
enum RowStatus {
    Working,
    Waiting,
    Error,
    Unread,
}

impl RowStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Working => tr("Агент работает", "Agent running"),
            Self::Waiting => tr("Требуется действие", "Action required"),
            Self::Error => tr("Ошибка", "Error"),
            Self::Unread => tr("Непрочитанные сообщения", "Unread messages"),
        }
    }

    fn paint(self, ui: &Ui, center: Pos2) {
        match self {
            Self::Working => egui::Spinner::new()
                .color(mint())
                .paint_at(ui, Rect::from_center_size(center, Vec2::splat(13.0))),
            Self::Waiting => {
                let amber = Color32::from_rgb(236, 188, 110);
                ui.painter().line_segment(
                    [center + vec2(0.0, -4.5), center + vec2(0.0, 0.5)],
                    Stroke::new(1.7_f32, amber),
                );
                ui.painter()
                    .circle_filled(center + vec2(0.0, 3.5), 1.0, amber);
            }
            Self::Error => {
                ui.painter()
                    .circle_stroke(center, 3.2, Stroke::new(1.4_f32, RED));
            }
            Self::Unread => {
                ui.painter().circle_filled(center, 3.2, mint());
            }
        }
    }
}

pub fn wide_button(ui: &mut Ui, kind: Icon, label: &str, hint: &str) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), PRIMARY_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let t = ui
        .ctx()
        .animate_bool_responsive(response.id, response.hovered() || response.has_focus());
    ui.painter()
        .rect_filled(rect, 9, WELL.lerp_to_gamma(active(), t));
    ui.painter().rect_stroke(
        rect,
        9,
        Stroke::new(1.0_f32, LINE.lerp_to_gamma(mint(), t * 0.7)),
        egui::StrokeKind::Inside,
    );
    glyph(
        ui,
        kind,
        pos2(rect.left() + 18.0, rect.center().y),
        14.0,
        mint(),
    );
    let galley = egui::WidgetText::from(RichText::new(label).color(TEXT)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 100.0).max(1.0),
        FontId::new(13.5, FontFamily::Name("medium".into())),
    );
    ui.painter().galley(
        pos2(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT,
    );
    let hint = ui
        .painter()
        .layout_no_wrap(hint.into(), FontId::proportional(11.5), QUIET);
    ui.painter().galley(
        pos2(
            rect.right() - 12.0 - hint.size().x,
            rect.center().y - hint.size().y / 2.0,
        ),
        hint,
        QUIET,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Aero {
    pub(super) fn layout(&mut self, ctx: &Context) {
        if self.sidebar {
            egui::SidePanel::left("projects")
                .default_width(252.0)
                .width_range(192.0..=350.0)
                .frame(Frame::new().fill(SIDE).inner_margin(Margin::same(12)))
                .show(ctx, |ui| self.navigation(ui));
        }
        if self.git_view.open {
            let folder = self.state.projects.iter().find_map(|project| {
                (Some(project.id) == self.state.active_project).then_some(project.path.as_path())
            });
            self.git_view.update(ctx, folder);
            self.git_view.dock(ctx);
        }
        self.subagent_panel(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BASE))
            .show(ctx, |ui| self.conversation(ui));
    }

    pub(super) fn toggle_git(&mut self, ctx: &Context) {
        self.git_view.open = !self.git_view.open;
        if self.git_view.open {
            self.git_view.refresh();
        }
        ctx.request_repaint();
    }

    fn navigation(&mut self, ui: &mut Ui) {
        let mut command = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), CONTROL_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(23.0, 28.0), Sense::hover());
                glyph(ui, Icon::Aero, mark.center(), 19.0, mint());
                ui.label(semibold("Aero").size(18.0).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let folder = icon(
                        ui,
                        Icon::Open,
                        tr("Открыть проект", "Open project"),
                        SIDEBAR_ICON_SIZE,
                    );
                    egui::Popup::menu(&folder).show(|ui| {
                        ui.set_width(240.0);
                        if ui.button(tr("Открыть проект…", "Open project…")).clicked() {
                            command = Some(Command::Open);
                            ui.close();
                        }
                        ui.separator();
                        ui.label(semibold(tr("Недавние проекты", "Recent projects")).color(QUIET));
                        if self.state.closed_projects.is_empty() {
                            ui.label(
                                RichText::new(tr("Нет закрытых проектов", "No closed projects"))
                                    .color(QUIET),
                            );
                        } else {
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                for project in &self.state.closed_projects {
                                    if ui
                                        .add(egui::Button::new(project.name()).truncate())
                                        .on_hover_text(project.path.display().to_string())
                                        .clicked()
                                    {
                                        command = Some(Command::OpenProject(project.path.clone()));
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                    if icon(
                        ui,
                        Icon::Search,
                        tr("Поиск по истории", "Search history"),
                        SIDEBAR_ICON_SIZE,
                    )
                    .clicked()
                    {
                        self.search_open = !self.search_open;
                        self.search_focus = self.search_open;
                        self.search.clear();
                    }
                });
            },
        );
        ui.add_space(12.0);
        if wide_button(ui, Icon::Add, tr("Новый чат", "New chat"), "Ctrl N").clicked() {
            command = Some(self.new_chat_command());
        }
        if self.state.active_project.is_some_and(|id| !self.state.is_standalone(id))
            && row(
                ui,
                tr("Чат без проекта", "Chat without a project"),
                Some(Icon::Add),
                false,
                0.0,
                ui.available_width(),
                RowIndicators::default(),
            )
            .on_hover_text(tr(
                "Рабочая папка — домашняя папка (Ctrl+Shift+N)",
                "Starts in your home folder (Ctrl+Shift+N)",
            ))
            .clicked()
        {
            command = Some(Command::NewStandalone);
        }
        ui.add_space(16.0);
        if self.search_open {
            let response = ui.add(
                text_field(&mut self.search)
                    .hint_text(tr("Поиск по истории", "Search history"))
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut self.search_focus) {
                response.request_focus();
            }
            if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.search_open = false;
                self.search.clear();
            }
            ui.add_space(6.0);
        }

        let history = self.history_open;
        if history {
            ui.label(semibold(tr("История чатов", "Chat history")).size(14.0));
        }
        let separator_height = 6.0;
        let footer_gap = 2.0;
        let footer_height =
            CONTROL_HEIGHT + separator_height + footer_gap + 2.0 * ui.spacing().item_spacing.y;
        let height = (ui.available_height() - footer_height).max(20.0);
        let search = self.search.trim().to_lowercase();
        let mut found = !history && search.is_empty();
        egui::ScrollArea::vertical().id_salt(("project-list", history)).max_height(height).show(ui, |ui| {
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            for project in self.state.chat_groups() {
                let standalone = self.state.is_standalone(project.id);
                let name = self.state.group_name(project);
                let project_matches = search.is_empty() || name.to_lowercase().contains(&search);
                let chats = project.chats.iter().filter(|chat| {
                    (history || !chat.archived) && (project_matches || chat.display_title().to_lowercase().contains(&search) || chat.items.iter().any(|item| {
                        matches!(item, crate::model::Item::Text { role: crate::model::Role::User | crate::model::Role::Agent, text, files } if text.to_lowercase().contains(&search) || files.iter().any(|file| file.name().to_lowercase().contains(&search)))
                    }))
                }).collect::<Vec<_>>();
                if chats.is_empty() && (standalone || history || !project_matches) {
                    continue;
                }
                found = true;
                ui.push_id(project.id, |ui| {
                    if history {
                        ui.add(egui::Label::new(semibold(&name).small().color(QUIET)).truncate());
                    } else {
                        let hovered = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), CONTROL_HEIGHT)));
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - SIDEBAR_ICON_SIZE - ui.spacing().item_spacing.x).max(40.0);
                            let kind = if project.collapsed && search.is_empty() { Icon::Right } else { Icon::Down };
                            let response = row(ui, &name, Some(kind), false, 0.0, width, RowIndicators::default());
                            if response.clicked() {
                                command = Some(Command::Toggle(project.id));
                            }
                            if standalone {
                                response.on_hover_text(project.path.display().to_string());
                            } else {
                                response.context_menu(|ui| {
                                    let can_close = !project.chats.iter().any(|chat| {
                                        self.runtime.get(&chat.id).is_some_and(super::Runtime::blocks_archive)
                                    });
                                    if ui.add_enabled(can_close, egui::Button::new(tr("Закрыть проект", "Close project")))
                                        .on_disabled_hover_text(tr(
                                            "Дождитесь завершения работы агентов.",
                                            "Wait for the agents to finish.",
                                        ))
                                        .clicked()
                                    {
                                        command = Some(Command::CloseProject(project.id));
                                        ui.close();
                                    }
                                    if ui.button(tr("Убрать проект…", "Remove project…")).clicked() {
                                        command = Some(Command::RemoveProject(project.id, name.clone()));
                                        ui.close();
                                    }
                                });
                            }
                            if hovered {
                                if icon(ui, Icon::Add, tr("Новый чат", "New chat"), SIDEBAR_ICON_SIZE).clicked() {
                                    command = Some(Command::New(project.id));
                                }
                            } else {
                                ui.add_space(SIDEBAR_ICON_SIZE);
                            }
                        });
                    }
                    if history || !project.collapsed || !search.is_empty() {
                        if chats.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.add(egui::Label::new(RichText::new(
                                    tr("Нет активных чатов", "No active chats"),
                                ).small().color(QUIET)).truncate());
                            });
                        }
                        for chat in chats {
                            ui.push_id(chat.id, |ui| {
                                let runtime = self.runtime.get(&chat.id);
                                let can_archive = !chat.archived && !runtime.is_some_and(super::Runtime::blocks_archive);
                                let activity = runtime.and_then(|runtime| {
                                    if runtime.needs_input() { Some(RowStatus::Waiting) }
                                    else if runtime.running || runtime.subagents.working() { Some(RowStatus::Working) }
                                    else if runtime.error.is_some() { Some(RowStatus::Error) }
                                    else { None }
                                });
                                let indicators = RowIndicators { activity, unread: chat.unread };
                                let archive = tr("Архивировать чат", "Archive chat");
                                let restore = tr("Восстановить чат", "Restore chat");
                                let response = ui.horizontal(|ui| {
                                    let width = ui.available_width();
                                    let hovered = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, vec2(width, CONTROL_HEIGHT)));
                                    let response = row(
                                        ui, chat.display_title(), chat.archived.then_some(Icon::Archive),
                                        self.state.selected == Some(chat.id), 12.0,
                                        if can_archive { width - SIDEBAR_ICON_SIZE - ui.spacing().item_spacing.x } else { width }, indicators,
                                    );
                                    let archive_focused = ui.memory(|mem| mem.has_focus(ui.next_auto_id()));
                                    if can_archive && (hovered || response.has_focus() || archive_focused) {
                                        if icon(ui, Icon::Archive, archive, SIDEBAR_ICON_SIZE).clicked() {
                                            command = Some(Command::Archive(project.id, chat.id));
                                        }
                                    }
                                    response
                                }).inner;
                                if response.clicked() {
                                    command = Some(Command::Select(project.id, chat.id));
                                }
                                if let Some(error) = runtime.and_then(|runtime| runtime.title_error.as_deref()) {
                                    response.clone().on_hover_text(format!(
                                        "{} {error}",
                                        tr("Не удалось создать название чата.", "Could not generate a chat title."),
                                    ));
                                }
                                if chat.archived {
                                    response.clone().on_hover_text(restore);
                                } else if can_archive && response.has_focus() && ui.input_mut(|input| {
                                    input.modifiers.matches_exact(egui::Modifiers::SHIFT)
                                        && input.consume_key(egui::Modifiers::SHIFT, egui::Key::Backspace)
                                }) {
                                    command = Some(Command::Archive(project.id, chat.id));
                                }
                                response.context_menu(|ui| {
                                    if ui.add_enabled(
                                        chat.has_context(),
                                        egui::Button::new(tr("Копировать контекст", "Copy context")),
                                    ).clicked() {
                                        ui.ctx().copy_text(chat.copyable_context());
                                        ui.close();
                                    }
                                    if chat.archived {
                                        if ui.button(restore).clicked() {
                                            command = Some(Command::Select(project.id, chat.id));
                                            ui.close();
                                        }
                                    } else if ui.add_enabled(can_archive, egui::Button::new(archive))
                                        .on_disabled_hover_text(tr("Дождитесь завершения работы агента", "Wait for the agent to finish"))
                                        .clicked()
                                    {
                                        command = Some(Command::Archive(project.id, chat.id));
                                        ui.close();
                                    }
                                    if ui.button(tr("Переименовать", "Rename")).clicked() {
                                        command = Some(Command::Rename(chat.id, chat.display_title().to_owned()));
                                        ui.close();
                                    }
                                    if ui.button(tr("Удалить", "Delete")).clicked() {
                                        command = Some(Command::Remove(chat.id, chat.display_title().to_owned()));
                                        ui.close();
                                    }
                                });
                            });
                        }
                    }
                });
                ui.add_space(6.0);
            }
            if !found {
                let message = if search.is_empty() {
                    tr("История пока пуста", "No chats in history yet")
                } else {
                    tr("Ничего не найдено", "No matches")
                };
                ui.label(RichText::new(message).small().color(QUIET));
            }
        });
        ui.add(egui::Separator::default().spacing(separator_height));
        ui.add_space(footer_gap);
        ui.horizontal(|ui| {
            let width = ui.available_width() - 2.0 * (ui.spacing().item_spacing.x + CONTROL_HEIGHT);
            if row(
                ui,
                tr("Настройки", "Settings"),
                Some(Icon::Settings),
                false,
                0.0,
                width,
                RowIndicators::default(),
            )
            .clicked()
            {
                command = Some(Command::Settings);
            }
            if icon_toggle(
                ui,
                Icon::Branches,
                tr("Изменения Git (Ctrl+Shift+G)", "Git changes (Ctrl+Shift+G)"),
                CONTROL_HEIGHT,
                self.git_view.open,
            )
            .clicked()
            {
                self.toggle_git(ui.ctx());
            }
            if row(
                ui,
                "",
                Some(Icon::History),
                history,
                1.0,
                CONTROL_HEIGHT,
                RowIndicators::default(),
            )
            .on_hover_text(tr("История (Ctrl+G)", "History (Ctrl+G)"))
            .clicked()
            {
                self.history_open = !history;
            }
        });
        if let Some(command) = command {
            self.apply(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chat, Project, State, presets};
    use uuid::Uuid;

    #[test]
    fn dark_button_style_survives_system_theme_changes() {
        let ctx = Context::default();
        theme(&ctx);

        for system_theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            let _ = ctx.run(
                egui::RawInput {
                    system_theme: Some(system_theme),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(ui.visuals().dark_mode);
                        assert_eq!(ui.visuals().widgets.inactive.weak_bg_fill, WELL);
                    });
                },
            );
        }
    }

    #[test]
    fn regular_controls_offer_full_height_click_targets() {
        let ctx = Context::default();
        fonts(&ctx);
        theme(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut value = String::new();
                for response in [
                    ui.button("Save"),
                    ui.add(text_field(&mut value).hint_text("Name")),
                    wide_button(ui, Icon::Add, "New chat", "Ctrl N"),
                    send_button(ui, false, true, "Send"),
                ] {
                    assert!(response.interact_rect.height() >= 36.0);
                }
            });
        });
    }

    #[test]
    fn narrow_chat_row_shows_only_the_highest_priority_status() {
        let ctx = Context::default();
        let title = "A long chat title that should not overlap the status indicator";
        for (activity, unread) in [
            (Some(RowStatus::Working), true),
            (Some(RowStatus::Waiting), true),
            (Some(RowStatus::Error), true),
            (None, true),
            (None, false),
        ] {
            let mut rect = Rect::NOTHING;
            let output = ctx.run(
                egui::RawInput {
                    time: Some(1.0),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        rect = row(
                            ui,
                            title,
                            None,
                            false,
                            12.0,
                            136.0,
                            RowIndicators { activity, unread },
                        )
                        .rect;
                    });
                },
            );
            let mut dot = None;
            let mut activity_visible = false;
            let mut title_right = None;
            for clipped in output.shapes {
                match clipped.shape {
                    Shape::Circle(circle) if circle.fill == mint() => dot = Some(circle),
                    Shape::Path(path) => {
                        assert!(matches!(activity, Some(RowStatus::Working)));
                        activity_visible |= path.points.iter().all(|p| p.x > rect.right() - 20.0);
                    }
                    Shape::LineSegment { points, .. } => {
                        assert!(matches!(activity, Some(RowStatus::Waiting)));
                        activity_visible |= points.iter().all(|p| p.x > rect.right() - 20.0);
                    }
                    Shape::Circle(circle) if circle.stroke.color == RED => {
                        assert!(matches!(activity, Some(RowStatus::Error)));
                        activity_visible |= circle.center.x > rect.right() - 20.0;
                    }
                    Shape::Text(text) => title_right = Some(text.pos.x + text.galley.size().x),
                    _ => {}
                }
            }
            assert_eq!(activity_visible, activity.is_some());
            assert_eq!(dot.is_some(), activity.is_none() && unread);
            if let Some(dot) = dot {
                assert_eq!(dot.center.x, rect.right() - 12.0);
            }
            if activity_visible || dot.is_some() {
                assert!(title_right.unwrap() < rect.right() - 20.0);
            }
        }
    }

    #[test]
    fn hover_cursor_distinguishes_actions_from_text_and_inactive_elements() {
        let ctx = Context::default();
        let mut positions = [Pos2::ZERO; 5];
        let mut text = String::new();
        let mut render = |positions: &mut [Pos2; 5], events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Area::new(egui::Id::new("cursor-test"))
                        .fixed_pos(pos2(20.0, 20.0))
                        .movable(false)
                        .show(ctx, |ui| {
                            positions[0] = ui.button("Action").rect.center();
                            positions[1] = ui
                                .add_enabled(false, egui::Button::new("Disabled"))
                                .rect
                                .center();
                            positions[2] = ui.text_edit_singleline(&mut text).rect.center();
                            positions[3] = ui.label("Selectable text").rect.center();
                            positions[4] = ui.allocate_space(vec2(150.0, 30.0)).1.center();
                        });
                    update_hover_cursor(ctx);
                },
            )
            .platform_output
            .cursor_icon
        };
        render(&mut positions, Vec::new());
        render(&mut positions, Vec::new());
        for (index, expected) in [
            egui::CursorIcon::PointingHand,
            egui::CursorIcon::Default,
            egui::CursorIcon::Text,
            egui::CursorIcon::Text,
            egui::CursorIcon::Default,
        ]
        .into_iter()
        .enumerate()
        {
            let pos = positions[index];
            assert_eq!(
                render(&mut positions, vec![egui::Event::PointerMoved(pos)]),
                expected,
                "widget {index}"
            );
        }
    }

    #[test]
    fn folder_menu_reopens_a_closed_project() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Recent fixture");
        std::fs::create_dir(&path).unwrap();
        app.apply(Command::OpenProject(path));
        let project = app.state.active_project.unwrap();
        app.apply(Command::CloseProject(project));

        let width = 228.0;
        let render = |app: &mut Aero, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_ui(vec2(width, 460.0), |ui| app.navigation(ui));
                    });
                },
            )
        };
        let click = |app: &mut Aero, pos| {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(app, vec![egui::Event::PointerMoved(pos)]);
            render(app, vec![pointer(true)]);
            render(app, vec![pointer(false)]);
            render(app, Vec::new())
        };
        let text_pos = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|clipped| match &clipped.shape {
                Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        let open_label = tr("Открыть проект…", "Open project…");
        let initial = render(&mut app, Vec::new());
        assert!(text_pos(&initial, open_label).is_none());

        let menu = click(&mut app, pos2(8.0 + width - 16.0, 26.0));
        let open = text_pos(&menu, open_label).expect("folder button opens the project menu");
        let recent = text_pos(&menu, "Recent fixture").expect("closed project is in the menu");
        assert!(open.y < recent.y);

        let closed = click(&mut app, recent);
        assert!(text_pos(&closed, open_label).is_none());
        assert_eq!(app.state.active_project, Some(project));
        assert!(app.state.closed_projects.is_empty());
    }

    #[test]
    fn sidebar_hides_standalone_group_without_active_chats() {
        let ctx = Context::default();
        let project_id = Uuid::new_v4();
        let state = State {
            standalone: Some(Project {
                id: project_id,
                path: "home".into(),
                collapsed: false,
                last_chat: None,
                chats: Vec::new(),
            }),
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        let group_visible = |app: &mut Aero| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_ui(vec2(228.0, 460.0), |ui| app.navigation(ui));
                    });
                },
            );
            output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, Shape::Text(text)
                    if text.galley.text() == tr("Без проекта", "No project"))
            })
        };

        assert!(!group_visible(&mut app));
        app.apply(Command::New(project_id));
        assert!(group_visible(&mut app));
        let chat_id = app.state.selected.unwrap();
        app.apply(Command::Archive(project_id, chat_id));
        assert!(!group_visible(&mut app));
        app.history_open = true;
        assert!(group_visible(&mut app));
        app.apply(Command::Select(project_id, chat_id));
        assert!(!app.history_open);
        assert!(group_visible(&mut app));
    }

    #[test]
    fn sidebar_archives_and_restores_a_chat_from_history() {
        let ctx = Context::default();
        let project_id = Uuid::new_v4();
        let mut chat = Chat::new(presets()[0].clone());
        chat.title = "Archive target".into();
        let chat_id = chat.id;
        let state = State {
            projects: vec![Project {
                id: project_id,
                path: "fixture".into(),
                collapsed: false,
                last_chat: Some(chat_id),
                chats: vec![chat],
            }],
            active_project: Some(project_id),
            selected: Some(chat_id),
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        let left = 8.0;
        let width = 228.0;
        let render = |app: &mut Aero, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_ui(vec2(width, 460.0), |ui| app.navigation(ui));
                    });
                },
            )
        };
        let text_pos = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
        };
        let title_pos = |output: &egui::FullOutput| text_pos(output, "Archive target");
        let empty_pos = |output: &egui::FullOutput| {
            text_pos(output, tr("Нет активных чатов", "No active chats"))
        };
        let click = |app: &mut Aero, pos| {
            let pointer = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            render(app, vec![egui::Event::PointerMoved(pos)]);
            render(app, vec![pointer(true)]);
            render(app, vec![pointer(false)]);
            render(app, Vec::new())
        };

        let initial = render(&mut app, Vec::new());
        let title = title_pos(&initial).expect("chat is in the active list");
        assert!(empty_pos(&initial).is_none());
        let archive = pos2(left + width - 14.0, title.y);
        let archived = click(&mut app, archive);
        assert!(title_pos(&archived).is_none());
        assert!(empty_pos(&archived).is_some());
        assert_eq!(app.state.selected, None);

        let history = render(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::G,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
        assert!(empty_pos(&history).is_none());
        let title = title_pos(&history).expect("archived chat is in history");
        click(&mut app, title);
        assert!(!app.history_open);
        assert_eq!(app.state.selected, Some(chat_id));
        assert!(!app.state.projects[0].chats[0].archived);
    }
}

pub fn accent(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(semibold(text).color(BASE))
            .fill(mint())
            .stroke(Stroke::NONE)
            .min_size(vec2(0.0, PRIMARY_HEIGHT))
            .corner_radius(9),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn send_button(ui: &mut Ui, running: bool, enabled: bool, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(PRIMARY_HEIGHT),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let background = if enabled {
        let resting = if running { RED } else { mint() };
        if response.hovered() {
            resting.lerp_to_gamma(TEXT, 0.35)
        } else {
            resting
        }
    } else {
        LINE
    };
    ui.painter().rect_filled(rect, 9, background);
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(2.0),
            7,
            Stroke::new(1.0_f32, BASE),
            egui::StrokeKind::Inside,
        );
    }
    glyph(
        ui,
        if running { Icon::Stop } else { Icon::Send },
        rect.center(),
        17.0,
        if enabled { BASE } else { QUIET },
    );
    let response = response.on_hover_text(label);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn status_mark(ui: &mut Ui, status: &str) {
    let (kind, color, label) = match status {
        "completed" => (Icon::Check, mint(), tr("Выполнено", "Completed")),
        "failed" => (Icon::Close, RED, tr("Ошибка", "Failed")),
        "in_progress" => (Icon::Activity, mint(), tr("Выполняется", "In progress")),
        "cancelled" => (Icon::Minus, QUIET, tr("Отменено", "Cancelled")),
        _ => (Icon::History, QUIET, tr("В ожидании", "Pending")),
    };
    let height = ui.text_style_height(&egui::TextStyle::Body).max(14.0);
    let (rect, response) = ui.allocate_exact_size(vec2(14.0, height), Sense::hover());
    glyph(ui, kind, rect.center(), 14.0, color);
    response.on_hover_text(label);
}
