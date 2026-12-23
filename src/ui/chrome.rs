use super::{Aero, Command};
use crate::locale::tr;
use lucide_icons::Icon as Lucide;
use std::{cell::Cell, sync::Arc};

use eframe::egui::{
    self, Align, Color32, Context, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::model::{DEFAULT_ACCENT, Settings, Theme};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub base: Color32,
    pub side: Color32,
    pub well: Color32,
    pub line: Color32,
    pub text: Color32,
    pub quiet: Color32,
    pub red: Color32,
    pub accent: Color32,
    light: bool,
}

thread_local! {
    static COLORS: Cell<Palette> = Cell::new(palette(Theme::Dark, DEFAULT_ACCENT));
}

pub(super) fn palette(theme: Theme, [r, g, b]: [u8; 3]) -> Palette {
    let tone = |dark: u32, light, black, graphite| {
        let rgb = match theme {
            Theme::Dark => dark,
            Theme::Light => light,
            Theme::Black => black,
            Theme::Graphite => graphite,
        };
        let [_, r, g, b] = rgb.to_be_bytes();
        Color32::from_rgb(r, g, b)
    };
    let light = theme == Theme::Light;
    let side = tone(0x1e1e1d, 0xedece6, 0x0c0c0c, 0x181b21);
    let well = tone(0x31312e, 0xffffff, 0x171717, 0x2a303a);
    let text = tone(0xf2f0e9, 0x262520, 0xf4f4f4, 0xedf0f5);
    let accent = Color32::from_rgb(r, g, b);
    // Keep the picked RGB intact in settings, but make links and focus rings legible.
    let surface = if light { side } else { well };
    let target = if light { Color32::BLACK } else { text };
    let accent = (0..=20)
        .map(|step| accent.lerp_to_gamma(target, step as f32 / 20.0))
        .find(|color| contrast(*color, surface) >= 4.5)
        .unwrap_or(text);
    Palette {
        base: tone(0x262624, 0xfaf9f5, 0x000000, 0x20242b),
        side,
        well,
        line: tone(0x474642, 0xceccc5, 0x343434, 0x424955),
        text,
        quiet: tone(0xb7b4ab, 0x656259, 0xbababa, 0xb6bfce),
        red: tone(0xf79c99, 0xab2f25, 0xff9999, 0xf79c99),
        accent,
        light,
    }
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let luminance = |color| {
        let rgb = egui::Rgba::from(color);
        0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn base_color() -> Color32 { COLORS.get().base }
pub fn side_color() -> Color32 { COLORS.get().side }
pub fn well_color() -> Color32 { COLORS.get().well }
pub fn line_color() -> Color32 { COLORS.get().line }
pub fn text_color() -> Color32 { COLORS.get().text }
pub fn quiet_color() -> Color32 { COLORS.get().quiet }
pub fn red_color() -> Color32 { COLORS.get().red }
pub fn mint() -> Color32 { COLORS.get().accent }

pub(super) fn reply_font(settings: &Settings) -> FontId {
    let family = if settings.serif {
        FontFamily::Name("display".into())
    } else {
        FontFamily::Proportional
    };
    FontId::new(settings.reply_size.clamp(13.0, 24.0), family)
}

pub fn apply_appearance(ctx: &Context, settings: &Settings) {
    COLORS.set(palette(settings.theme, settings.accent));
    theme(ctx);
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(egui::TextStyle::Name("reply".into()), reply_font(settings));
    });
}

#[cfg(windows)]
pub(super) fn window_theme(ctx: &Context, theme: Theme) {
    let native = if theme == Theme::Light {
        egui::SystemTheme::Light
    } else {
        egui::SystemTheme::Dark
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(native));
}

pub const CONTROL_HEIGHT: f32 = 36.0;
pub const PRIMARY_HEIGHT: f32 = 40.0;
pub const TEXT_FIELD_MARGIN: Margin = Margin::symmetric(8, 8);
const SIDEBAR_ICON_SIZE: f32 = 32.0;

pub fn active() -> Color32 {
    let colors = COLORS.get();
    if colors.light {
        colors.side.lerp_to_gamma(colors.accent, 0.16)
    } else {
        colors.well.lerp_to_gamma(colors.accent, 0.11)
    }
}

pub fn semibold(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name("semibold".into()))
}

pub fn fonts(ctx: &Context) {
    let mut fonts = egui::FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 5] = [
        ("lucide", lucide_icons::LUCIDE_FONT_BYTES),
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
    fonts.families.insert(FontFamily::Name("lucide".into()), vec!["lucide".into()]);
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut display = fallback.clone();
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("WINDIR")
        && let Ok(bytes) = std::fs::read(std::path::PathBuf::from(root).join(r"Fonts\georgia.ttf"))
    {
        fonts.font_data.insert(
            "georgia".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        display.insert(0, "georgia".into());
    }
    fonts.families.insert(FontFamily::Name("display".into()), display);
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
    let light = COLORS.get().light;
    ctx.set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
    let (mint, active) = (mint(), active());
    let mut style = (*ctx.style()).clone();
    if !super::subagents::animations_enabled() {
        style.animation_time = 0.0;
    }
    style.visuals = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    style.visuals.override_text_color = None;
    style.visuals.panel_fill = base_color();
    style.visuals.window_fill = side_color();
    style.visuals.extreme_bg_color = base_color();
    style.visuals.faint_bg_color = well_color();
    style.visuals.code_bg_color = well_color();
    style.visuals.hyperlink_color = mint;
    style.visuals.error_fg_color = red_color();
    style.visuals.selection.bg_fill = mint.gamma_multiply(0.35);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, mint);
    style.visuals.text_cursor.stroke = Stroke::new(1.5_f32, mint);
    style.visuals.window_stroke = Stroke::new(1.0_f32, line_color());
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
        widget.bg_fill = well_color();
        widget.weak_bg_fill = well_color();
        widget.bg_stroke = Stroke::new(1.0_f32, line_color());
        widget.fg_stroke = Stroke::new(1.0_f32, text_color());
        widget.corner_radius = 8.into();
    }
    style.visuals.widgets.hovered.weak_bg_fill = active;
    style.visuals.widgets.hovered.bg_fill = active;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, mint.gamma_multiply(0.55));
    style.visuals.widgets.active.weak_bg_fill = active;
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, mint);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, quiet_color());
    // Strong text (markdown bold) reads from the active widget stroke.
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, if light { Color32::BLACK } else { Color32::WHITE });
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
        (egui::TextStyle::Body, FontId::proportional(15.0)),
        (egui::TextStyle::Name("reply".into()), FontId::new(17.5, FontFamily::Name("display".into()))),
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
    Files,
    Terminal,
    Maximize,
    Restore,
    Pin,
    Connect,
    Attach,
    AttachmentMenu,
    Aero,
    Add,
    Open,
    Search,
    Settings,
    Back,
    Appearance,
    Agents,
    Skills,
    Reset,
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
        quiet_color().lerp_to_gamma(text_color(), t)
    };
    let center = rect.center();
    let size = size.min(18.0);
    match kind {
        Icon::AttachmentMenu => {
            let angle = morph_progress(ui, &response, popup_open(&response))
                * std::f32::consts::FRAC_PI_4;
            paint_lucide(ui.painter(), Lucide::Plus, center, size, color, angle);
        }
        Icon::Copy => {
            let now = ui.input(|i| i.time);
            let key = response.id.with("copy-feedback");
            if response.clicked() {
                ui.data_mut(|data| data.insert_temp(key, now + 1.2));
            }
            let until = ui.data(|data| data.get_temp::<f64>(key)).unwrap_or(now);
            if until > now {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(until - now));
            }
            let t = morph_progress(ui, &response, until > now);
            let ink = color.lerp_to_gamma(mint(), t);
            for (icon, opacity) in [(Lucide::Copy, 1.0 - t), (Lucide::CopyCheck, t)] {
                if opacity > 0.0 {
                    paint_lucide(ui.painter(), icon, center, size, ink.gamma_multiply(opacity), 0.0);
                }
            }
        }
        _ => glyph(ui, kind, center, size, color),
    }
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

fn morph_progress(ui: &Ui, response: &Response, active: bool) -> f32 {
    let instant = ui.style().animation_time == 0.0
        || (response.has_focus() && !response.hovered())
        || ui.input(|i| i.key_pressed(egui::Key::Escape));
    ui.ctx().animate_bool_with_time_and_easing(
        response.id.with("icon-morph"),
        active,
        if instant { 0.0 } else { 0.16 },
        egui::emath::easing::cubic_in_out,
    )
}

pub(super) fn popup_open(response: &Response) -> bool {
    egui::Popup::is_id_open(&response.ctx, egui::Popup::default_response_id(response))
}

pub(super) fn popup_chevron(ui: &Ui, response: &Response, center: Pos2, color: Color32, open: bool) {
    let t = morph_progress(ui, response, open);
    // Interpolate the three vertices of Lucide's chevron-down and chevron-up on its 24px grid.
    let unit = 15.0 / 24.0;
    let x = 6.0 * unit;
    let y = 3.0 * unit * (1.0 - 2.0 * t);
    let points = [center + vec2(-x, -y), center + vec2(0.0, y), center + vec2(x, -y)];
    ui.painter().add(Shape::line(points.to_vec(), Stroke::new(2.0 * unit, color)));
    for end in [points[0], points[2]] {
        ui.painter().circle_filled(end, unit, color);
    }
}

pub(super) fn disclosure_chevron(ui: &mut Ui, openness: f32, response: &Response) {
    paint_lucide(
        ui.painter(), Lucide::ChevronRight, response.rect.center(), 16.0,
        ui.style().interact(response).text_color(), openness * std::f32::consts::FRAC_PI_2,
    );
}

fn paint_lucide(painter: &egui::Painter, icon: Lucide, center: Pos2, size: f32, color: Color32, angle: f32) {
    let font = FontId::new(size, FontFamily::Name("lucide".into()));
    let galley = painter.layout_no_wrap(char::from(icon).to_string(), font, color);
    let origin = center - galley.rect.center().to_vec2();
    painter.add(egui::epaint::TextShape::new(origin, galley, color)
        .with_angle_and_anchor(angle, egui::Align2::CENTER_CENTER));
}

pub fn paint_glyph(painter: &egui::Painter, kind: Icon, center: Pos2, size: f32, color: Color32) {
    let p = |x, y| center + vec2(x, y) * (size / 16.0);
    let icon = match kind {
        Icon::Files => Lucide::Files,
        Icon::Terminal => Lucide::Terminal,
        Icon::Maximize => Lucide::Square,
        Icon::Restore => Lucide::PanelsTopLeft,
        Icon::Pin => Lucide::Pin,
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
            return;
        }
        Icon::Connect => Lucide::Plug,
        Icon::Attach => Lucide::Paperclip,
        Icon::Add | Icon::AttachmentMenu => Lucide::Plus,
        Icon::Open => Lucide::FolderOpen,
        Icon::Search => Lucide::Search,
        Icon::Settings => Lucide::Settings,
        Icon::Back => Lucide::ArrowLeft,
        Icon::Appearance => Lucide::Palette,
        Icon::Agents => Lucide::Bot,
        Icon::Skills => Lucide::BookOpen,
        Icon::Reset => Lucide::RotateCcw,
        Icon::Folder => Lucide::Folder,
        Icon::Archive => Lucide::Archive,
        Icon::History => Lucide::History,
        Icon::Down => Lucide::ChevronDown,
        Icon::Right => Lucide::ChevronRight,
        Icon::Sidebar => Lucide::PanelLeft,
        Icon::Branches => Lucide::GitBranch,
        Icon::Refresh => Lucide::RotateCw,
        Icon::Close => Lucide::X,
        Icon::Edit => Lucide::Pencil,
        Icon::Send => Lucide::ArrowUp,
        Icon::Stop => Lucide::Square,
        Icon::Flame => Lucide::Flame,
        Icon::Copy => Lucide::Copy,
        Icon::Check => Lucide::Check,
        Icon::Activity => Lucide::Activity,
        Icon::Minus => Lucide::Minus,
    };
    paint_lucide(painter, icon, center, size, color, 0.0);
}

pub(super) fn navigation_row(
    ui: &mut Ui,
    name: &str,
    kind: Option<Icon>,
    selected: bool,
    width: f32,
) -> Response {
    row(ui, name, kind, selected, 0.0, width, RowIndicators::default())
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
    if !ui.is_rect_visible(rect) {
        return response;
    }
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
            16.0,
            if selected { mint() } else { quiet_color() },
        );
        text_left = rect.left() + inset + 30.0;
    }
    let color = if selected {
        text_color()
    } else {
        quiet_color().lerp_to_gamma(text_color(), t)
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
    let elided = text.elided;
    let top = rect.center().y - text.size().y / 2.0;
    ui.painter().galley(pos2(text_left, top), text, quiet_color());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if elided { response.on_hover_text(name) } else { response };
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
            Self::Waiting => paint_lucide(
                ui.painter(), Lucide::CircleAlert, center, 15.0, Color32::from_rgb(236, 188, 110), 0.0,
            ),
            Self::Error => paint_lucide(ui.painter(), Lucide::CircleX, center, 15.0, red_color(), 0.0),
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
    ui.painter().rect_filled(rect, 9, side_color().lerp_to_gamma(active(), t));
    let center = pos2(rect.left() + 16.0, rect.center().y);
    if matches!(kind, Icon::Add) {
        ui.painter().circle_filled(center, 10.0, mint());
        glyph(ui, kind, center, 13.0, side_color());
    } else {
        glyph(ui, kind, center, 17.0, text_color());
    }
    let galley = egui::WidgetText::from(RichText::new(label).color(text_color())).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 100.0).max(1.0),
        FontId::new(13.5, FontFamily::Name("medium".into())),
    );
    ui.painter().galley(
        pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color(),
    );
    let hint = ui
        .painter()
        .layout_no_wrap(hint.into(), FontId::proportional(11.5), quiet_color());
    ui.painter().galley(
        pos2(
            rect.right() - 12.0 - hint.size().x,
            rect.center().y - hint.size().y / 2.0,
        ),
        hint,
        quiet_color(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Aero {
    pub(super) fn layout(&mut self, ctx: &Context) {
        let expanded = egui::SidePanel::left("projects")
                .default_width(268.0)
                .width_range(192.0..=350.0)
                .show_separator_line(false)
                .frame(Frame::new().fill(side_color()).inner_margin(Margin::same(12)));
        let compact = egui::SidePanel::left("compact-navigation")
                .exact_width(54.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().fill(side_color()).inner_margin(Margin::symmetric(9, 12)));
        egui::SidePanel::show_animated_between(ctx, self.sidebar, compact, expanded, |ui, progress| {
            if progress > 0.0 {
                if progress < 1.0 {
                    ui.disable();
                    ui.set_opacity(progress);
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                }
                self.navigation(ui);
            } else {
                    if icon(ui, Icon::Sidebar, tr("Развернуть (Ctrl+B)", "Expand (Ctrl+B)"), CONTROL_HEIGHT).clicked() {
                        self.sidebar = true;
                    }
                    ui.add_space(10.0);
                    if icon(ui, Icon::Add, tr("Новый чат (Ctrl+N)", "New chat (Ctrl+N)"), CONTROL_HEIGHT).clicked() {
                        self.apply(self.new_chat_command());
                    }
                    if icon(ui, Icon::Search, tr("Поиск (Ctrl+F)", "Search (Ctrl+F)"), CONTROL_HEIGHT).clicked() {
                        self.sidebar = true;
                        self.search_open = true;
                        self.search_focus = true;
                    }
                    if icon(ui, Icon::Open, tr("Открыть проект", "Open project"), CONTROL_HEIGHT).clicked() {
                        self.apply(Command::Open);
                    }
                    if icon(ui, Icon::History, tr("История", "History"), CONTROL_HEIGHT).clicked() {
                        self.sidebar = true;
                        self.history_open = true;
                    }
                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if icon(ui, Icon::Settings, tr("Настройки (Ctrl+,)", "Settings (Ctrl+,)"), CONTROL_HEIGHT).clicked() {
                            self.apply(Command::Settings);
                        }
                        if icon_toggle(ui, Icon::Branches, tr("Изменения Git", "Git changes"), CONTROL_HEIGHT, self.git_view.open).clicked() {
                            self.toggle_git(ctx);
                        }
                    });
            }
        });
        let project = self.state.projects.iter().find(|p| Some(p.id) == self.state.active_project);
        let folder = project.map(|p| p.path.as_path());
        self.files.workspace(folder);
        self.terminal.panel(ctx, folder);
        self.files.panel(ctx);
        if self.git_view.open {
            let folder = self.state.projects.iter().find_map(|project| {
                (Some(project.id) == self.state.active_project).then_some(project.path.as_path())
            });
            self.git_view.update(ctx, folder);
            self.git_view.dock(ctx);
        }
        self.subagent_panel(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(side_color()).inner_margin(Margin { left: 0, right: 8, top: 8, bottom: 8 }))
            .show(ctx, |ui| {
                Frame::new().fill(base_color()).corner_radius(16).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.conversation(ui);
                });
            });
    }

    pub(super) fn toggle_git(&mut self, ctx: &Context) {
        self.git_view.open = !self.git_view.open;
        if self.git_view.open {
            self.files.open = false;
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
                ui.label(RichText::new("Aero").family(FontFamily::Name("display".into())).size(24.0).color(text_color()));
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
                        ui.label(semibold(tr("Недавние проекты", "Recent projects")).color(quiet_color()));
                        if self.state.closed_projects.is_empty() {
                            ui.label(
                                RichText::new(tr("Нет закрытых проектов", "No closed projects"))
                                    .color(quiet_color()),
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
                        Icon::Sidebar,
                        tr("Свернуть (Ctrl+B)", "Collapse (Ctrl+B)"),
                        SIDEBAR_ICON_SIZE,
                    )
                    .clicked()
                    {
                        self.sidebar = false;
                    }
                });
            },
        );
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 3.0;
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
        if self.search_open {
            let (response, close) = ui.horizontal(|ui| {
                let response = ui.add_sized(
                    [(ui.available_width() - CONTROL_HEIGHT - ui.spacing().item_spacing.x).max(40.0), CONTROL_HEIGHT],
                    text_field(&mut self.search).hint_text(tr("Чаты, сообщения, файлы", "Chats, messages, files")),
                );
                let close = icon(ui, Icon::Close, tr("Закрыть поиск", "Close search"), CONTROL_HEIGHT);
                (response, close.clicked())
            }).inner;
            if std::mem::take(&mut self.search_focus) {
                response.request_focus();
            }
            if response.changed() {
                self.desktop.history_matches.clear();
            }
            if close || (!self.desktop.palette && !self.desktop.find
                && ui.input(|input| input.key_pressed(egui::Key::Escape))) {
                self.search_open = false;
                self.search.clear();
                self.desktop.history_matches.clear();
            }
        } else if wide_button(ui, Icon::Search, tr("Поиск", "Search"), "Ctrl F").clicked() {
            self.search_open = true;
            self.search_focus = true;
        }
        if wide_button(ui, Icon::Folder, tr("Открыть папку", "Open folder"), "Ctrl O").clicked() {
            command = Some(Command::Open);
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (history, label) in [(false, tr("Чаты", "Chats")), (true, tr("История", "History"))] {
                let selected = self.history_open == history;
                let tab = egui::Button::new(semibold(label).size(13.0).color(if selected { text_color() } else { quiet_color() }))
                    .stroke(Stroke::NONE)
                    .fill(if selected { well_color() } else { side_color() });
                if ui.add_sized([width, 32.0], tab).clicked() {
                    self.history_open = history;
                }
            }
        });
        ui.add_space(5.0);
        let history = self.history_open;
        let separator_height = 6.0;
        let footer_gap = 2.0;
        let footer_height =
            CONTROL_HEIGHT + separator_height + footer_gap + 2.0 * ui.spacing().item_spacing.y;
        let height = (ui.available_height() - footer_height).max(20.0);
        let search = self.search.trim().to_lowercase();
        let offset = if history {
            time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC)
        } else { time::UtcOffset::UTC };
        let mut found = false;
        egui::ScrollArea::vertical().id_salt(("project-list", history)).max_height(height).show(ui, |ui| {
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            for project in self.state.chat_groups() {
                let standalone = self.state.is_standalone(project.id);
                let name = self.state.group_name(project);
                let project_matches = search.is_empty() || name.to_lowercase().contains(&search);
                let mut chats = project.chats.iter().filter(|chat| {
                    (history || !chat.archived) && (project_matches ||
                        *self.desktop.history_matches.entry(chat.id).or_insert_with(|| {
                            chat.display_title().to_lowercase().contains(&search) || chat.items.iter().any(|item| {
                                matches!(item, crate::model::Item::Text { role: crate::model::Role::User | crate::model::Role::Agent, text, files } if text.to_lowercase().contains(&search) || files.iter().any(|file| file.name().to_lowercase().contains(&search)))
                            })
                        }))
                }).collect::<Vec<_>>();
                if history {
                    chats.sort_by_key(|chat| std::cmp::Reverse(chat.updated));
                } else {
                    chats.sort_by_key(|chat| !chat.pinned);
                }
                if chats.is_empty() && (standalone || history || !project_matches) {
                    continue;
                }
                found = true;
                ui.push_id(project.id, |ui| {
                    if history {
                        ui.add(egui::Label::new(semibold(&name).small().color(quiet_color())).truncate());
                    } else {
                        let hovered = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), CONTROL_HEIGHT)));
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - SIDEBAR_ICON_SIZE - ui.spacing().item_spacing.x).max(40.0);
                            let kind = if project.collapsed && search.is_empty() { Icon::Right } else if standalone { Icon::Down } else { Icon::Folder };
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
                            if hovered || self.state.active_project == Some(project.id) {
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
                                ).small().color(quiet_color())).truncate());
                            });
                        }
                        let mut previous_date = None;
                        for chat in chats {
                            if history {
                                let day = (chat.updated > 0).then(|| time::OffsetDateTime::from_unix_timestamp(chat.updated).ok())
                                    .flatten().map(|date| date.to_offset(offset).date());
                                if previous_date != Some(day) {
                                    let label = day.map_or_else(|| tr("Без даты", "Undated").to_owned(), |d| d.to_string());
                                    ui.label(RichText::new(label).small().color(quiet_color()));
                                    previous_date = Some(day);
                                }
                            }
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
                                    let selected = self.state.selected == Some(chat.id);
                                    if selected && can_archive {
                                        ui.painter().rect_filled(Rect::from_min_size(ui.cursor().min, vec2(width, CONTROL_HEIGHT)), 8, active());
                                    }
                                    let response = row(
                                        ui, chat.display_title(), if chat.archived { Some(Icon::Archive) } else { chat.pinned.then_some(Icon::Pin) },
                                        selected, 14.0,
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
                                    if ui.button(if chat.pinned { tr("Открепить", "Unpin") } else { tr("Закрепить", "Pin") }).clicked() {
                                        command = Some(Command::Pin(chat.id));
                                        ui.close();
                                    }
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
                let message = if !history && search.is_empty() {
                    tr("Здесь появятся ваши чаты", "Your chats will appear here")
                } else if search.is_empty() {
                    tr("История пока пуста", "No chats in history yet")
                } else {
                    tr("Ничего не найдено", "No matches")
                };
                ui.label(RichText::new(message).small().color(quiet_color()));
            }
        });
        ui.add(egui::Separator::default().spacing(separator_height));
        ui.add_space(footer_gap);
        ui.horizontal(|ui| {
            let width = ui.available_width() - ui.spacing().item_spacing.x - CONTROL_HEIGHT;
            if navigation_row(
                ui,
                tr("Настройки", "Settings"),
                Some(Icon::Settings),
                false,
                width,
            )
            .on_hover_text(tr("Настройки (Ctrl+,)", "Settings (Ctrl+,)"))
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
    fn custom_accents_remain_readable_on_each_theme() {
        for theme in [Theme::Dark, Theme::Light, Theme::Black, Theme::Graphite] {
            for rgb in [DEFAULT_ACCENT, [0; 3], [255; 3], [32, 36, 43], [250, 249, 245]] {
                let colors = palette(theme, rgb);
                for surface in [colors.base, colors.side, colors.well] {
                    assert!(contrast(colors.accent, surface) >= 4.5);
                }
            }
        }
    }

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
                        assert_eq!(ui.visuals().widgets.inactive.weak_bg_fill, well_color());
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
    fn icon_morph_reverses_in_flight_and_respects_reduced_motion() {
        let ctx = Context::default();
        let frame = |time, active| {
            let mut progress = 0.0;
            let input = egui::RawInput { time: Some(time), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (_, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    progress = morph_progress(ui, &response, active);
                });
            });
            progress
        };
        assert_eq!(frame(0.0, false), 0.0);
        frame(0.02, true);
        let opening = frame(0.04, true);
        let reversing = frame(0.05, false);
        assert!(reversing > 0.0 && reversing < opening && opening < 1.0);
        ctx.style_mut(|style| style.animation_time = 0.0);
        assert_eq!(frame(0.06, true), 1.0);
        assert_eq!(frame(0.07, false), 0.0);
    }

    #[test]
    fn narrow_chat_row_shows_only_the_highest_priority_status() {
        let ctx = Context::default();
        fonts(&ctx);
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
                    Shape::Text(text) if text.galley.text().chars().count() == 1 => {
                        let expected = match activity {
                            Some(RowStatus::Waiting) => Lucide::CircleAlert,
                            Some(RowStatus::Error) => Lucide::CircleX,
                            _ => panic!("unexpected activity icon"),
                        };
                        assert_eq!(text.galley.text(), char::from(expected).to_string());
                        activity_visible = text.pos.x + text.galley.size().x / 2.0 > rect.right() - 20.0;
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
        let resting = if running { red_color() } else { mint() };
        if response.hovered() {
            resting.lerp_to_gamma(text_color(), 0.35)
        } else {
            resting
        }
    } else {
        line_color()
    };
    ui.painter().rect_filled(rect.shrink(2.0), 12, background);
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(4.0),
            10,
            Stroke::new(1.0_f32, base_color()),
            egui::StrokeKind::Inside,
        );
    }
    glyph(
        ui,
        if running { Icon::Stop } else { Icon::Send },
        rect.center(),
        17.0,
        if enabled { base_color() } else { quiet_color() },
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
        "failed" => (Icon::Close, red_color(), tr("Ошибка", "Failed")),
        "in_progress" => (Icon::Activity, mint(), tr("Выполняется", "In progress")),
        "cancelled" => (Icon::Minus, quiet_color(), tr("Отменено", "Cancelled")),
        _ => (Icon::History, quiet_color(), tr("В ожидании", "Pending")),
    };
    let height = ui.text_style_height(&egui::TextStyle::Body).max(14.0);
    let (rect, response) = ui.allocate_exact_size(vec2(14.0, height), Sense::hover());
    glyph(ui, kind, rect.center(), 14.0, color);
    response.on_hover_text(label);
}
