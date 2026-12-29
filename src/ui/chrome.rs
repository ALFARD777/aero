use super::{
    Aero, Command,
    menu::{self, Placement},
};
use crate::locale::tr;
use lucide_icons::Icon as Lucide;
use std::{cell::Cell, collections::HashMap, sync::Arc};

use eframe::egui::{
    self, Align, Color32, Context, FontFamily, FontId, Frame, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::model::{Chat, DEFAULT_ACCENT, FolderIcon, Item, Project, Role, Settings, Theme};
use uuid::Uuid;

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

pub(super) fn warning_color() -> Color32 {
    if COLORS.get().light {
        Color32::from_rgb(131, 84, 17)
    } else {
        Color32::from_rgb(236, 188, 110)
    }
}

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
const HISTORY_ROW_HEIGHT: f32 = 46.0;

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
    Unpin,
    Trash,
    Connect,
    Attach,
    AttachmentMenu,
    File,
    Link,
    Lines,
    ExternalLink,
    Compact,
    Aero,
    Add,
    Open,
    Search,
    Command,
    Alert,
    Settings,
    Back,
    Appearance,
    Agents,
    Skills,
    Reset,
    Folder,
    NewFolder,
    FolderMark(FolderIcon, Color32),
    More,
    Archive,
    History,
    Up,
    Down,
    Right,
    Sidebar,
    Branches,
    Refresh,
    Close,
    Edit,
    Send,
    Mic,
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
    let open = matches!(kind, Icon::AttachmentMenu | Icon::Open | Icon::Settings | Icon::More) && popup_open(&response);
    let lit = (response.hovered() || response.has_focus() || open) && ui.is_enabled();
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
            let angle = morph_progress(ui, &response, open)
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
        Icon::Unpin => Lucide::PinOff,
        Icon::Trash => Lucide::Trash2,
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
        Icon::File => Lucide::FileText,
        Icon::Link => Lucide::Link2,
        Icon::Lines => Lucide::ListOrdered,
        Icon::ExternalLink => Lucide::ExternalLink,
        Icon::Compact => Lucide::Shrink,
        Icon::Add | Icon::AttachmentMenu => Lucide::Plus,
        Icon::Open => Lucide::FolderOpen,
        Icon::Search => Lucide::Search,
        Icon::Command => Lucide::Command,
        Icon::Alert => Lucide::CircleAlert,
        Icon::Settings => Lucide::Settings,
        Icon::Back => Lucide::ArrowLeft,
        Icon::Appearance => Lucide::Palette,
        Icon::Agents => Lucide::Bot,
        Icon::Skills => Lucide::BookOpen,
        Icon::Reset => Lucide::RotateCcw,
        Icon::Folder => Lucide::Folder,
        Icon::NewFolder => Lucide::FolderPlus,
        Icon::FolderMark(mark, ink) => {
            let icon = match mark {
                FolderIcon::Folder => Lucide::Folder,
                FolderIcon::Briefcase => Lucide::Briefcase,
                FolderIcon::Code => Lucide::CodeXml,
                FolderIcon::Rocket => Lucide::Rocket,
                FolderIcon::Flask => Lucide::FlaskConical,
                FolderIcon::Book => Lucide::BookOpen,
                FolderIcon::Gamepad => Lucide::Gamepad2,
                FolderIcon::House => Lucide::House,
                FolderIcon::Star => Lucide::Star,
                FolderIcon::Heart => Lucide::Heart,
            };
            return paint_lucide(painter, icon, center, size, ink, 0.0);
        }
        Icon::More => Lucide::Ellipsis,
        Icon::Archive => Lucide::Archive,
        Icon::History => Lucide::History,
        Icon::Up => Lucide::ChevronUp,
        Icon::Down => Lucide::ChevronDown,
        Icon::Right => Lucide::ChevronRight,
        Icon::Sidebar => Lucide::PanelLeft,
        Icon::Branches => Lucide::GitBranch,
        Icon::Refresh => Lucide::RotateCw,
        Icon::Close => Lucide::X,
        Icon::Edit => Lucide::Pencil,
        Icon::Send => Lucide::ArrowUp,
        Icon::Mic => Lucide::Mic,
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
    row(ui, (name, None), kind, selected, 0.0, width, RowIndicators::default())
}

fn row(
    ui: &mut Ui,
    (name, detail): (&str, Option<&str>),
    kind: Option<Icon>,
    selected: bool,
    inset: f32,
    width: f32,
    indicators: RowIndicators,
) -> Response {
    let height = if detail.is_some() { HISTORY_ROW_HEIGHT } else { CONTROL_HEIGHT };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let status = indicators.status();
    response.widget_info(|| {
        let label = if matches!(kind, Some(Icon::History)) {
            tr("История", "History").into()
        } else {
            let mut label = name.to_owned();
            if let Some(detail) = detail {
                label.push_str(" · ");
                label.push_str(detail);
            }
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
    let lit = response.hovered() || response.has_focus() || popup_open(&response);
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
    let folder = matches!(kind, Some(Icon::FolderMark(..)));
    let color = if folder || selected || indicators.unread || detail.is_some() {
        text_color()
    } else {
        quiet_color().lerp_to_gamma(text_color(), t)
    };
    let family = if folder {
        FontFamily::Name("semibold".into())
    } else if selected || indicators.unread {
        FontFamily::Name("medium".into())
    } else {
        FontFamily::Proportional
    };
    let max_text = (rect.right() - text_left - if status.is_some() { 26.0 } else { 10.0 }).max(1.0);
    let text = egui::WidgetText::from(RichText::new(name).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        max_text,
        FontId::new(13.5, family),
    );
    let mut elided = text.elided;
    let top = if detail.is_some() { rect.top() + 5.0 } else { rect.center().y - text.size().y / 2.0 };
    let detail_top = top + text.size().y + 1.0;
    ui.painter().galley(pos2(text_left, top), text, quiet_color());
    if let Some(detail) = detail {
        let detail = egui::WidgetText::from(detail).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            max_text,
            FontId::proportional(11.5),
        );
        elided |= detail.elided;
        ui.painter().galley(pos2(text_left, detail_top), detail, quiet_color());
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if elided {
        response.on_hover_text(detail.map_or_else(|| name.to_owned(), |detail| format!("{name}\n{detail}")))
    } else {
        response
    };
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
    fn for_chat(chat: &Chat, runtime: Option<&super::Runtime>) -> Self {
        let activity = runtime.and_then(|runtime| {
            if runtime.needs_input() { Some(RowStatus::Waiting) }
            else if runtime.running || runtime.subagents.working() { Some(RowStatus::Working) }
            else if runtime.error.is_some() { Some(RowStatus::Error) }
            else { None }
        });
        Self { activity, unread: chat.unread }
    }

    fn status(&self) -> Option<RowStatus> {
        self.activity.or(self.unread.then_some(RowStatus::Unread))
    }
}

// A collapsed folder shows the most urgent status among its chats.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RowStatus {
    Waiting,
    Error,
    Working,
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
                ui.painter(), Lucide::CircleAlert, center, 15.0, warning_color(), 0.0,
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
    let fill = if matches!(kind, Icon::Add) { well_color() } else { side_color() };
    ui.painter().rect_filled(rect, 9, fill.lerp_to_gamma(active(), t));
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 9, Stroke::new(1.0_f32, mint()), egui::StrokeKind::Inside);
    }
    let center = pos2(rect.left() + 16.0, rect.center().y);
    if matches!(kind, Icon::Add) {
        ui.painter().circle_filled(center, 10.0, mint());
        glyph(ui, kind, center, 13.0, side_color());
    } else {
        glyph(ui, kind, center, 17.0, text_color());
    }
    let hint = (rect.width() >= 178.0 && !hint.is_empty()).then(|| {
        ui.painter().layout_no_wrap(hint.into(), FontId::proportional(11.5), quiet_color())
    });
    let reserved = hint.as_ref().map_or(12.0, |hint| hint.size().x + 22.0);
    let galley = egui::WidgetText::from(RichText::new(label).color(text_color())).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (rect.width() - 36.0 - reserved).max(1.0),
        FontId::new(13.5, FontFamily::Name("medium".into())),
    );
    ui.painter().galley(
        pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color(),
    );
    if let Some(hint) = hint {
        ui.painter().galley(
            pos2(rect.right() - 12.0 - hint.size().x, rect.center().y - hint.size().y / 2.0),
            hint,
            quiet_color(),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

type ChatGroup<'a> = (&'a Project, String, Vec<&'a Chat>);

struct DraggedProject(Uuid);

#[derive(Default)]
pub(super) struct HistoryMatch {
    index: usize,
    result: Option<(usize, bool)>,
}

impl HistoryMatch {
    // Searchable messages are append-only. Keep the first hit or the last
    // message, which can still grow as more chunks arrive.
    fn matches(&mut self, chat: &Chat, query: &str, remaining: &mut usize) -> Option<bool> {
        if chat.display_title().to_lowercase().contains(query) {
            return Some(true);
        }
        while let Some(item) = chat.items.get(self.index) {
            if let Item::Text {
                role: Role::User | Role::Agent,
                text,
                files,
            } = item
            {
                let hit = match self.result {
                    Some((len, hit)) if len == text.len() => hit,
                    _ => {
                        if *remaining == 0 {
                            return None;
                        }
                        *remaining = remaining.saturating_sub(text.len());
                        let hit = text.to_lowercase().contains(query)
                            || files
                                .iter()
                                .any(|file| file.name().to_lowercase().contains(query));
                        self.result = Some((text.len(), hit));
                        hit
                    }
                };
                if hit || self.index + 1 == chat.items.len() {
                    return Some(hit);
                }
            }
            self.index += 1;
            self.result = None;
        }
        Some(false)
    }
}

fn history_date(day: Option<time::Date>, today: time::Date) -> String {
    match day {
        Some(day) if day == today => tr("Сегодня", "Today").into(),
        Some(day) if Some(day) == today.previous_day() => tr("Вчера", "Yesterday").into(),
        Some(day) => tr(
            &format!("{:02}.{:02}.{}", day.day(), u8::from(day.month()), day.year()),
            &format!("{} {}, {}", day.month(), day.day(), day.year()),
        ).into(),
        None => tr("Без даты", "Undated").into(),
    }
}

impl Aero {
    pub(super) fn layout(&mut self, ctx: &Context) {
        let expanded = egui::SidePanel::left("projects")
                .exact_width(288.0)
                .resizable(false)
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
                    if icon(ui, Icon::Add, tr("Новый чат (Ctrl+N)", "New chat (Ctrl+N)"), CONTROL_HEIGHT).clicked() {
                        self.apply(self.new_chat_command());
                    }
                    if icon(ui, Icon::Search, tr("Поиск (Ctrl+F)", "Search (Ctrl+F)"), CONTROL_HEIGHT).clicked() {
                        self.focus_sidebar_search();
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

    pub(super) fn focus_sidebar_search(&mut self) {
        self.sidebar = true;
        self.search_focus = true;
    }

    pub(super) fn clear_sidebar_search(&mut self) {
        self.search.clear();
        self.desktop.history_matches.clear();
    }

    fn sidebar_search(&mut self, ui: &mut Ui) -> bool {
        let mut frame = Frame::new().fill(base_color()).corner_radius(8)
            .inner_margin(Margin::symmetric(8, 0))
            .stroke(Stroke::new(1.0_f32, line_color())).begin(ui);
        let id = ui.make_persistent_id("sidebar-search");
        let (field, clear) = frame.content_ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, CONTROL_HEIGHT), Sense::hover());
            glyph(ui, Icon::Search, rect.center(), 15.0, quiet_color());
            let empty = self.search.is_empty();
            let reserved = if empty { 0.0 } else { 26.0 + ui.spacing().item_spacing.x };
            let response = ui.add(text_field(&mut self.search)
                .id(id)
                .frame(false)
                .margin(Margin::symmetric(0, 6))
                .desired_width((ui.available_width() - reserved).max(1.0))
                .hint_text(if self.history_open {
                    tr("Поиск в истории", "Search history")
                } else {
                    tr("Поиск в чатах", "Search chats")
                }))
                .on_hover_text(tr(
                    "Поиск по названиям, сообщениям и файлам (Ctrl+F)",
                    "Search titles, messages, and files (Ctrl+F)",
                ));
            let clear = !empty && icon(ui, Icon::Close, tr("Очистить поиск", "Clear search"), 26.0).clicked();
            (response, clear)
        }).inner;
        if (ui.is_enabled() && std::mem::take(&mut self.search_focus)) || clear {
            field.request_focus();
        }
        if field.has_focus() {
            frame.frame.stroke.color = mint();
        }
        frame.end(ui);
        if clear {
            self.clear_sidebar_search();
        } else if field.changed() {
            self.desktop.history_matches.clear();
        }
        clear || field.changed()
    }

    fn navigation(&mut self, ui: &mut Ui) {
        let mut command = None;
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), PRIMARY_HEIGHT),
            Layout::right_to_left(Align::Center),
            |ui| {
                let folder = icon(ui, Icon::Open, tr("Открыть проект (Ctrl+O)", "Open project (Ctrl+O)"), CONTROL_HEIGHT);
                menu::show(&folder, Placement::Below, 292.0, |menu| {
                    let open = menu::action(Icon::Open, tr("Открыть проект…", "Open project…"))
                        .shortcut(tr("Ctrl+O", "Ctrl+O"));
                    if menu.add(open).clicked() {
                        command = Some(Command::Open);
                    }
                    if menu.add(menu::action(Icon::NewFolder, tr("Новая папка…", "New folder…"))).clicked() {
                        command = Some(Command::NewFolder(None));
                    }
                    menu.separator();
                    menu.heading(tr("Недавние проекты", "Recent projects"));
                    if self.state.closed_projects.is_empty() {
                        menu.inset(|ui| {
                            ui.label(RichText::new(tr("Нет закрытых проектов", "No closed projects"))
                                .size(13.0).color(quiet_color()));
                        });
                    } else {
                        for project in &self.state.closed_projects {
                            if menu.add(menu::action(Icon::Folder, &self.state.group_label(project)))
                                .on_hover_text(project.path.display().to_string()).clicked()
                            {
                                command = Some(Command::OpenProject(project.path.clone()));
                            }
                        }
                    }
                });
                if wide_button(ui, Icon::Add, tr("Новый чат", "New chat"), "Ctrl+N")
                    .on_hover_text(tr("Новый чат (Ctrl+N)", "New chat (Ctrl+N)")).clicked()
                    {
                        command = Some(self.new_chat_command());
                    }
            },
        );
        if self.state.active_project.is_some_and(|id| !self.state.is_standalone(id))
            && navigation_row(
                ui,
                tr("Чат без проекта", "Chat without a project"),
                Some(Icon::Add),
                false,
                ui.available_width(),
            )
            .on_hover_text(tr(
                "Рабочая папка — домашняя папка (Ctrl+Shift+N)",
                "Starts in your home folder (Ctrl+Shift+N)",
            ))
            .clicked()
        {
            command = Some(Command::NewStandalone);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
            for (history, label) in [(false, tr("Чаты", "Chats")), (true, tr("История", "History"))] {
                let selected = self.history_open == history;
                let tab = sidebar_tab(label, selected, 13.0);
                let response = ui.add_sized([width, CONTROL_HEIGHT], tab);
                let response = if history {
                    response.on_hover_text(tr("История (Ctrl+G)", "History (Ctrl+G)"))
                } else {
                    response
                };
                if response.clicked() {
                    self.history_open = history;
                }
            }
        });
        let history = self.history_open;
        let search_changed = if history {
            self.sidebar_search(ui)
        } else {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - CONTROL_HEIGHT - ui.spacing().item_spacing.x).max(1.0);
                let changed = ui.allocate_ui_with_layout(
                    vec2(width, CONTROL_HEIGHT), Layout::top_down(Align::Min),
                    |ui| self.sidebar_search(ui),
                ).inner;
                if icon(ui, Icon::NewFolder, tr("Новая папка для проектов", "New folder for projects"), CONTROL_HEIGHT).clicked() {
                    command = Some(Command::NewFolder(None));
                }
                changed
            }).inner
        };
        if history {
            ui.horizontal(|ui| {
                for (archived, label) in [(false, tr("Все чаты", "All chats")), (true, tr("Архив", "Archive"))] {
                    let selected = self.archive_only == archived;
                    if ui.add(sidebar_tab(label, selected, 12.0).min_size(vec2(0.0, 28.0)))
                        .clicked()
                    {
                        self.archive_only = archived;
                    }
                }
            });
        }
        ui.add_space(6.0);
        let separator_height = 6.0;
        let footer_gap = 2.0;
        let footer_height =
            CONTROL_HEIGHT + separator_height + footer_gap + 2.0 * ui.spacing().item_spacing.y;
        let height = (ui.available_height() - footer_height).max(20.0);
        let search = self.search.trim().to_lowercase();
        let filtering = !search.is_empty();
        let archive_only = history && self.archive_only;
        let show_folders = !history && !filtering && !self.state.folders.is_empty();
        let reveal = self.reveal_folder.take();
        // Spread new searches over frames, finishing each message for Unicode case conversion.
        let mut remaining = 256 * 1024;
        let mut searching = false;
        let mut chat_matches = |chat: &Chat| {
            let hit = self
                .desktop
                .history_matches
                .entry(chat.id)
                .or_default()
                .matches(chat, &search, &mut remaining);
            searching |= hit.is_none();
            hit == Some(true)
        };
        let groups: Vec<_> = self.state.chat_groups().filter_map(|project| {
            let name = if history || filtering {
                self.state.group_label(project)
            } else {
                self.state.group_name(project)
            };
            let project_matches = !filtering || name.to_lowercase().contains(&search);
            let chats: Vec<_> = project.chats.iter().filter(|chat| {
                (if archive_only { chat.archived } else { history || !chat.archived })
                    && (project_matches || chat_matches(chat))
            }).collect();
            let show_empty = !history && !filtering && !self.state.is_standalone(project.id);
            (!chats.is_empty() || show_empty).then_some((project, name, chats))
        }).collect();
        let mut list = egui::ScrollArea::vertical()
            .id_salt(("project-list", history, archive_only, filtering))
            .max_height(height);
        if search_changed {
            list = list.vertical_scroll_offset(0.0);
        }
        if searching {
            ui.ctx().request_repaint();
        }
        let mut search_history = false;
        list.show(ui, |ui| {
            ui.set_min_height(height);
            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
            if groups.is_empty() && searching {
                ui.spinner();
            } else if groups.is_empty() && !show_folders {
                let (title, detail) = if filtering {
                    (tr("Ничего не найдено", "No matches"),
                     tr("Попробуйте другой запрос.", "Try a different search."))
                } else if archive_only {
                    (tr("Архив пуст", "Archive is empty"),
                     tr("Здесь будут архивные чаты.", "Archived chats appear here."))
                } else if history {
                    (tr("История пока пуста", "No chats in history yet"),
                     tr("Здесь будут чаты из открытых проектов и чаты без проекта.",
                        "Chats from open projects and standalone chats appear here."))
                } else {
                    (tr("Нет активных чатов", "No active chats"),
                     tr("Создайте чат или откройте проект.", "Start a chat or open a project."))
                };
                Frame::new().inner_margin(Margin::symmetric(8, 8)).show(ui, |ui| {
                    ui.label(semibold(title).size(13.0).color(text_color()));
                    ui.label(RichText::new(detail).small().color(quiet_color()));
                    if filtering && !history {
                        search_history = ui.link(tr("Искать в истории", "Search history")).clicked();
                    }
                });
            } else if history {
                let mut rows: Vec<_> = groups.iter().flat_map(|(project, name, chats)| {
                    chats.iter().map(move |&chat| (project.id, name.as_str(), chat))
                }).collect();
                rows.sort_by_key(|(_, _, chat)| std::cmp::Reverse(chat.updated));
                let offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
                let today = time::OffsetDateTime::now_utc().to_offset(offset).date();
                let mut previous = None;
                for (project, name, chat) in rows {
                    let day = (chat.updated > 0)
                        .then(|| time::OffsetDateTime::from_unix_timestamp(chat.updated).ok())
                        .flatten().map(|date| date.to_offset(offset).date());
                    if previous != Some(day) {
                        if previous.is_some() {
                            ui.add_space(8.0);
                        }
                        sidebar_heading(ui, &history_date(day, today));
                        previous = Some(day);
                    }
                    let detail = if chat.archived {
                        format!("{} · {name}", tr("Архив", "Archived"))
                    } else {
                        name.to_owned()
                    };
                    self.chat_row(ui, project, chat, Some(&detail), 0.0, &mut command);
                }
            } else if show_folders {
                self.project_tree(ui, groups, reveal, &mut command);
            } else {
                for group in groups {
                    self.project_group(ui, group, filtering, &mut command);
                }
            }
        });
        if search_history {
            self.history_open = true;
            self.archive_only = false;
        }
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

    fn project_tree(
        &self,
        ui: &mut Ui,
        groups: Vec<ChatGroup<'_>>,
        reveal: Option<Uuid>,
        command: &mut Option<Command>,
    ) {
        let mut sections = HashMap::new();
        for group in groups {
            let id = group.0.id;
            if self.state.is_standalone(id) {
                self.project_group(ui, group, false, command);
            } else {
                let parent = self.state.folder_for(id).map(|folder| folder.id);
                sections.entry(parent).or_insert_with(Vec::new).push(group);
            }
        }
        for (index, folder) in self.state.folders.iter().enumerate() {
            let projects = sections.remove(&Some(folder.id)).unwrap_or_default();
            let section = ui.push_id(folder.id, |ui| {
                let header = self.folder_heading(ui, index, &projects, command);
                if reveal == Some(folder.id) {
                    header.scroll_to_me(None);
                }
                if !folder.collapsed {
                    let body = Frame::new().inner_margin(Margin { left: 20, ..Margin::ZERO }).show(ui, |ui| {
                        if projects.is_empty() {
                            let (label, hint, action) = if self.state.projects.is_empty() {
                                (
                                    tr("Открыть проект…", "Open project…"),
                                    tr("Выберите папку проекта на диске", "Choose a project directory on disk"),
                                    Command::OpenInFolder(folder.id),
                                )
                            } else {
                                (
                                    tr("Добавить проекты…", "Add projects…"),
                                    tr("Или перетащите сюда проект из списка", "Or drag a project here from the list"),
                                    Command::EditFolder(folder.id),
                                )
                            };
                            if navigation_row(ui, label, Some(Icon::Add), false, ui.available_width())
                                .on_hover_text(hint).clicked()
                            {
                                *command = Some(action);
                            }
                        }
                        for group in projects {
                            self.project_group(ui, group, false, command);
                        }
                    });
                    let rect = body.response.rect;
                    ui.painter().vline(rect.left() + 15.0, rect.y_range(), (1.0, line_color()));
                }
            });
            self.folder_drop_target(ui, &section.response, Some(folder.id), command);
            ui.add_space(6.0);
        }
        let loose = sections.remove(&None).unwrap_or_default();
        let dragging = egui::DragAndDrop::has_payload_of_type::<DraggedProject>(ui.ctx());
        if !loose.is_empty() || dragging {
            let section = ui.scope(|ui| {
                ui.set_min_width(ui.available_width());
                sidebar_heading(ui, tr("Без папки", "No folder"));
                for group in loose {
                    self.project_group(ui, group, false, command);
                }
            });
            self.folder_drop_target(ui, &section.response, None, command);
        }
        if dragging && let Some(pos) = ui.ctx().pointer_hover_pos().filter(|p| ui.clip_rect().contains(*p)) {
            let edge = (ui.clip_rect().top() + 24.0 - pos.y).max(0.0)
                - (pos.y + 24.0 - ui.clip_rect().bottom()).max(0.0);
            if edge != 0.0 {
                let delta = edge * 18.0 * ui.input(|i| i.stable_dt.min(0.05));
                ui.scroll_with_delta_animation(vec2(0.0, delta), egui::style::ScrollAnimation::none());
                ui.ctx().request_repaint();
            }
        }
    }

    fn folder_heading(
        &self,
        ui: &mut Ui,
        index: usize,
        projects: &[ChatGroup<'_>],
        command: &mut Option<Command>,
    ) -> Response {
        let folder = &self.state.folders[index];
        let mut indicators = RowIndicators::default();
        if folder.collapsed {
            indicators.activity = projects.iter().flat_map(|(_, _, chats)| chats)
                .filter_map(|chat| RowIndicators::for_chat(chat, self.runtime.get(&chat.id)).status())
                .min();
        }
        ui.horizontal(|ui| {
            let count = ui.painter().layout_no_wrap(
                projects.len().to_string(), FontId::proportional(12.0), quiet_color(),
            );
            let width = ui.available_width() - SIDEBAR_ICON_SIZE - count.size().x
                - 2.0 * ui.spacing().item_spacing.x;
            let selected = folder.collapsed && self.state.active_project
                .is_some_and(|id| folder.projects.contains(&id));
            let row = row(
                ui, (&folder.name, None), Some(folder.marker(self.state.settings.theme)),
                selected, 20.0, width.max(1.0), indicators,
            );
            let chevron = if folder.collapsed { Icon::Right } else { Icon::Down };
            glyph(ui, chevron, pos2(row.rect.left() + 15.0, row.rect.center().y), 16.0, quiet_color());
            if row.clicked() {
                *command = Some(Command::ToggleFolder(folder.id));
            }
            ui.add(egui::Label::new(count).selectable(false))
                .on_hover_text(tr("Количество открытых проектов", "Number of open projects"));
            let more = icon(ui, Icon::More, tr("Меню папки", "Folder menu"), SIDEBAR_ICON_SIZE);
            self.folder_menu(&row, &more, index, command);
        }).response
    }

    fn folder_drop_target(&self, ui: &Ui, section: &Response, target: Option<Uuid>, command: &mut Option<Command>) {
        if let Some(project) = section.dnd_hover_payload::<DraggedProject>()
            && self.state.folder_for(project.0).map(|folder| folder.id) != target
        {
            ui.painter().rect_stroke(section.rect, 8, (1.5, mint()), egui::StrokeKind::Inside);
            if let Some(project) = section.dnd_release_payload::<DraggedProject>() {
                *command = Some(Command::MoveProject(project.0, target));
            }
        }
    }

    fn project_group(
        &self,
        ui: &mut Ui,
        (project, name, mut chats): ChatGroup<'_>,
        filtering: bool,
        command: &mut Option<Command>,
    ) {
        ui.push_id(project.id, |ui| {
            if filtering {
                sidebar_heading(ui, &name);
            } else {
                self.project_heading(ui, project, &name, command);
            }
            if !project.collapsed || filtering {
                let nested = !filtering && self.state.folder_for(project.id).is_some();
                let inset = if nested { 28.0 } else { 14.0 };
                if chats.is_empty() {
                    Frame::new().inner_margin(Margin::symmetric(if nested { 38 } else { 18 }, 2)).show(ui, |ui| {
                        ui.weak(tr("Нет активных чатов", "No active chats"));
                    });
                }
                chats.sort_by_key(|chat| (!chat.pinned, std::cmp::Reverse(chat.updated)));
                for chat in chats {
                    self.chat_row(ui, project.id, chat, None, inset, command);
                }
            }
        });
        ui.add_space(6.0);
    }

    fn project_heading(&self, ui: &mut Ui, project: &Project, name: &str, command: &mut Option<Command>) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - SIDEBAR_ICON_SIZE - ui.spacing().item_spacing.x).max(1.0);
            let chevron = if project.collapsed { Icon::Right } else { Icon::Down };
            let row = navigation_row(ui, name, Some(chevron), false, width)
                .on_hover_text(project.path.display().to_string());
            if row.clicked() {
                *command = Some(Command::Toggle(project.id));
            }
            if !self.state.is_standalone(project.id) {
                if !self.state.folders.is_empty() {
                    let drag = row.interact(Sense::drag());
                    if drag.drag_started_by(egui::PointerButton::Primary) {
                        drag.dnd_set_drag_payload(DraggedProject(project.id));
                    }
                    if drag.dragged() && egui::DragAndDrop::has_payload_of_type::<DraggedProject>(ui.ctx()) {
                        egui::Tooltip::for_widget(&drag).at_pointer().gap(12.0).show(|ui| {
                            ui.add(egui::Label::new(semibold(name)).truncate());
                        });
                    }
                }
                menu::show(&row, Placement::Context, 268.0, |menu| {
                    menu.heading(name);
                    let can_close = !project.chats.iter().any(|chat| {
                        self.runtime.get(&chat.id).is_some_and(|runtime| {
                            runtime.connecting || runtime.blocks_archive()
                        })
                    });
                    if menu.add_enabled(can_close, menu::action(Icon::Close, tr("Закрыть проект", "Close project")))
                        .on_disabled_hover_text(tr("Дождитесь завершения работы агентов.", "Wait for the agents to finish."))
                        .clicked()
                    {
                        *command = Some(Command::CloseProject(project.id));
                    }
                    menu.separator();
                    self.project_destinations(menu, project.id, command);
                    menu.separator();
                    if menu.add(menu::action(Icon::Trash, tr("Убрать проект…", "Remove project…"))).clicked() {
                        *command = Some(Command::RemoveProject(project.id, name.to_owned()));
                    }
                });
            }
            if icon(ui, Icon::Add, tr("Новый чат в этой группе", "New chat in this group"), SIDEBAR_ICON_SIZE).clicked() {
                *command = Some(Command::New(project.id));
            }
        });
    }

    fn chat_row(&self, ui: &mut Ui, project: Uuid, chat: &Chat, detail: Option<&str>, inset: f32, command: &mut Option<Command>) {
        let height = if detail.is_some() {
            HISTORY_ROW_HEIGHT
        } else {
            CONTROL_HEIGHT
        };
        let slot = Rect::from_min_size(ui.next_widget_position(), vec2(ui.available_width(), height));
        if !ui.clip_rect().expand(height).intersects(slot) && !egui::Popup::is_any_open(ui.ctx()) {
            ui.advance_cursor_after_rect(slot);
            return;
        }
        ui.push_id(chat.id, |ui| {
            let runtime = self.runtime.get(&chat.id);
            let can_archive = !chat.archived && !runtime.is_some_and(super::Runtime::blocks_archive);
            let archive = tr("Архивировать чат", "Archive chat");
            let restore = tr("Восстановить чат", "Restore chat");
            let title = chat.display_title();
            let response = ui.allocate_ui_with_layout(
                vec2(ui.available_width(), height),
                Layout::left_to_right(Align::Center),
                |ui| {
                let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
                let selected = self.state.selected == Some(chat.id);
                let has_action = can_archive || chat.archived;
                if selected && has_action {
                    ui.painter().rect_filled(rect, 8, active());
                }
                let width = rect.width() - if has_action { SIDEBAR_ICON_SIZE + ui.spacing().item_spacing.x } else { 0.0 };
                let response = row(
                    ui, (title, detail), chat.pinned.then_some(Icon::Pin),
                    selected, inset, width, RowIndicators::for_chat(chat, runtime),
                );
                let action_focused = ui.memory(|mem| mem.has_focus(ui.next_auto_id()));
                if chat.archived {
                    if icon(ui, Icon::Reset, restore, SIDEBAR_ICON_SIZE).clicked() {
                        *command = Some(Command::Select(project, chat.id));
                    }
                } else if can_archive && (selected || ui.rect_contains_pointer(rect) || response.has_focus() || action_focused)
                    && icon(ui, Icon::Archive, archive, SIDEBAR_ICON_SIZE).clicked()
                {
                    *command = Some(Command::Archive(project, chat.id));
                }
                response
                },
            ).inner;
            if response.clicked() {
                *command = Some(Command::Select(project, chat.id));
            }
            if let Some(error) = runtime.and_then(|runtime| runtime.title_error.as_deref()) {
                response.clone().on_hover_text(format!(
                    "{} {error}",
                    tr("Не удалось создать название чата.", "Could not generate a chat title."),
                ));
            }
            if chat.archived {
                response.clone().on_hover_text(restore);
            } else if can_archive && (response.has_focus() || popup_open(&response)) && ui.input_mut(|input| {
                input.modifiers.matches_exact(egui::Modifiers::SHIFT)
                    && input.consume_key(egui::Modifiers::SHIFT, egui::Key::Backspace)
            }) {
                egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&response));
                *command = Some(Command::Archive(project, chat.id));
            }
            menu::show(&response, Placement::Context, 316.0, |menu| {
                if let Some(action) = self.chat_actions(menu, project, chat, true) {
                    *command = Some(action);
                }
            });
        });
    }

    pub(super) fn chat_actions(
        &self,
        menu: &mut menu::Menu<'_>,
        project: Uuid,
        chat: &Chat,
        sidebar: bool,
    ) -> Option<Command> {
        let title = chat.display_title();
        menu.heading(title);
        let pin = if chat.pinned {
            menu::action(Icon::Unpin, tr("Открепить", "Unpin"))
        } else {
            menu::action(Icon::Pin, tr("Закрепить", "Pin"))
        };
        let mut command = None;
        if menu.add(pin).clicked() {
            command = Some(Command::Pin(chat.id));
        }
        if menu.add(menu::action(Icon::Edit, tr("Переименовать", "Rename"))).clicked() {
            command = Some(Command::Rename(chat.id, title.to_owned()));
        }
        if menu.add_enabled(chat.has_context(), menu::action(Icon::Copy, tr("Копировать контекст", "Copy context")))
            .on_disabled_hover_text(tr("В чате пока нет контекста.", "This chat has no context yet."))
            .clicked()
        {
            menu.ui.ctx().copy_text(chat.copyable_context());
        }
        if chat.archived {
            if menu.add(menu::action(Icon::Reset, tr("Восстановить чат", "Restore chat"))).clicked() {
                command = Some(Command::Select(project, chat.id));
            }
        } else {
            let mut archive = menu::action(Icon::Archive, tr("Архивировать чат", "Archive chat"));
            if sidebar {
                archive = archive.shortcut(tr("Shift+Backspace", "Shift+Backspace"));
            }
            let can_archive = !self.runtime.get(&chat.id).is_some_and(super::Runtime::blocks_archive);
            if menu.add_enabled(can_archive, archive)
                .on_disabled_hover_text(tr("Дождитесь завершения работы агента", "Wait for the agent to finish"))
                .clicked()
            {
                command = Some(Command::Archive(project, chat.id));
            }
        }
        if sidebar {
            menu.separator();
            if menu.add(menu::action(Icon::Trash, tr("Удалить", "Delete"))).clicked() {
                command = Some(Command::Remove(chat.id, title.to_owned()));
            }
        }
        command
    }
}

fn sidebar_heading(ui: &mut Ui, label: &str) {
    Frame::new().inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.add(egui::Label::new(semibold(label).small().color(quiet_color())).truncate());
    });
}

fn sidebar_tab(label: &str, selected: bool, size: f32) -> egui::Button<'_> {
    let text = semibold(label)
        .size(size)
        .color(if selected { text_color() } else { quiet_color() });
    let button = egui::Button::new(text).small().selected(selected)
        .frame_when_inactive(selected).truncate();
    if selected { button.fill(active()) } else { button }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{State, presets};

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
                    primary_button(ui, Icon::Send, true, "Send"),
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
                            (title, None),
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
    fn chat_menu_near_the_window_edge_keeps_disabled_actions_inert() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let project = Uuid::new_v4();
        let mut chat = Chat::new(presets()[0].clone());
        chat.title = "A very long conversation title ".repeat(10);
        app.runtime.entry(chat.id).or_default().running = true;
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(360.0, 300.0));
        let render = |events| {
            let mut command = None;
            let output = ctx.run(
                egui::RawInput { screen_rect: Some(viewport), events, ..Default::default() },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(240.0);
                        app.chat_row(ui, project, &chat, None, 14.0, &mut command);
                    });
                },
            );
            (output, command)
        };
        let click = |pos, button| {
            let event = |pressed| egui::Event::PointerButton {
                pos, button, pressed, modifiers: egui::Modifiers::NONE,
            };
            render(vec![egui::Event::PointerMoved(pos), event(true)]);
            render(vec![event(false)]).1
        };
        render(vec![]);
        let anchor = pos2(334.0, 265.0);
        assert!(click(anchor, egui::PointerButton::Secondary).is_none());
        let (open, _) = render(vec![]);
        let item = |label: &str| {
            open.shapes.iter().find_map(|clipped| match &clipped.shape {
                Shape::Text(text) if text.galley.text() == label => {
                    let rect = Rect::from_min_size(text.pos, text.galley.size());
                    assert!(viewport.contains_rect(rect) && clipped.clip_rect.contains_rect(rect));
                    Some(rect.center())
                }
                _ => None,
            }).unwrap_or_else(|| panic!("missing menu item: {label}"))
        };
        let pin = item(tr("Закрепить", "Pin"));
        let archive = item(tr("Архивировать чат", "Archive chat"));
        let delete = item(tr("Удалить", "Delete"));
        assert!(pin.y < archive.y && archive.y < delete.y);
        assert!(click(archive, egui::PointerButton::Primary).is_none());
        assert!(egui::Popup::is_any_open(&ctx));
        let command = click(pos2(anchor.x - 28.0, pin.y), egui::PointerButton::Primary);
        assert!(matches!(command, Some(Command::Pin(id)) if id == chat.id));
        assert!(!egui::Popup::is_any_open(&ctx));
    }

    fn sidebar_frame(ctx: &Context, app: &mut Aero, events: Vec<egui::Event>) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0))),
                events,
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui(vec2(228.0, 460.0), |ui| app.navigation(ui));
                });
                app.dialogs(ctx);
            },
        )
    }

    fn pointer(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn sidebar_click(ctx: &Context, app: &mut Aero, pos: Pos2) -> egui::FullOutput {
        sidebar_frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
        sidebar_frame(ctx, app, vec![pointer(pos, true)]);
        sidebar_frame(ctx, app, vec![pointer(pos, false)]);
        sidebar_frame(ctx, app, Vec::new())
    }

    fn text_pos(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
        output.shapes.iter().rev().find_map(|clipped| match &clipped.shape {
            Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
    }

    #[test]
    fn history_search_resumes_and_rechecks_the_growing_reply() {
        let mut chat = Chat::new(presets()[0].clone());
        chat.append(Role::User, "test");
        chat.append(Role::Thought, "пример");
        chat.append(Role::Agent, "ПРИ");
        let mut search = HistoryMatch::default();
        assert_eq!(search.matches(&chat, "пример", &mut 4), None);
        assert_eq!(search.matches(&chat, "пример", &mut 6), Some(false));
        chat.append(Role::Agent, "мер");
        chat.append(Role::User, "next");
        assert_eq!(search.matches(&chat, "пример", &mut 12), Some(true));
    }

    #[test]
    fn sidebar_search_includes_messages_prepended_by_session_load() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let mut project = Project::new("Work".into());
        let mut chat = Chat::new(presets()[0].clone());
        let id = chat.id;
        chat.title = "Example".into();
        chat.import_history = true;
        chat.append(Role::User, "live");
        chat.append(Role::Agent, "more");
        project.chats.push(chat);
        app.state.projects.push(project);
        app.search = "find".into();
        assert!(text_pos(&sidebar_frame(&ctx, &mut app, vec![]), "Example").is_none());

        let generation = Uuid::new_v4();
        app.runtime.entry(id).or_default().generation = Some(generation);
        let earlier = Item::Text {
            role: Role::User,
            text: "find".into(),
            files: vec![],
        };
        app.send
            .send((id, generation, crate::acp::Event::ImportedHistory(vec![earlier])))
            .unwrap();
        app.events(&ctx);
        assert!(text_pos(&sidebar_frame(&ctx, &mut app, vec![]), "Example").is_some());
    }

    #[test]
    fn folder_editor_groups_multiple_projects_and_deletes_only_the_folder() {
        let ctx = Context::default();
        let (one, two) = (Uuid::new_v4(), Uuid::new_v4());
        let chat = Chat::new(presets()[0].clone());
        let state = serde_json::from_value(serde_json::json!({
            "projects": [
                {"id": one, "path": "First", "chats": [&chat]},
                {"id": two, "path": "Second", "chats": []},
            ],
            "active_project": one, "selected": chat.id,
        })).unwrap();
        let mut app = Aero::with_state(&ctx, state, None, None);
        let click = |app: &mut Aero, output: &egui::FullOutput, label: &str| {
            let pos = text_pos(output, label).unwrap_or_else(|| panic!("missing control: {label}"));
            sidebar_click(&ctx, app, pos)
        };
        let initial = sidebar_frame(&ctx, &mut app, vec![]);
        click(&mut app, &initial, &char::from(Lucide::FolderPlus).to_string());
        let editor = sidebar_frame(&ctx, &mut app, vec![egui::Event::Text("  Studio  ".into())]);
        let editor = click(&mut app, &editor, &char::from(Lucide::Rocket).to_string());
        let editor = click(&mut app, &editor, "First");
        let editor = click(&mut app, &editor, "Second");
        let grouped = click(&mut app, &editor, tr("Создать", "Create"));
        let folder = app.state.folder_for(one).unwrap();
        assert_eq!(folder.name, "Studio");
        assert!(folder.icon == FolderIcon::Rocket && folder.projects.contains(&two));
        assert!(text_pos(&grouped, "Studio").is_some());

        let menu = click(&mut app, &grouped, &char::from(Lucide::Ellipsis).to_string());
        let confirm = click(&mut app, &menu, tr("Удалить папку…", "Delete folder…"));
        assert_eq!(app.state.folders.len(), 1);
        let restored = click(&mut app, &confirm, tr("Удалить папку", "Delete folder"));
        assert!(app.state.folders.is_empty());
        assert!(text_pos(&restored, "First").is_some() && text_pos(&restored, "Second").is_some());
        assert_eq!(app.state.selected, Some(chat.id));
        assert_eq!(app.state.projects[0].chats[0].id, chat.id);
    }

    #[test]
    fn dragging_projects_and_searching_collapsed_folders() {
        let ctx = Context::default();
        let (project, folder) = (Uuid::new_v4(), Uuid::new_v4());
        let mut chat = Chat::new(presets()[0].clone());
        chat.title = "Release notes".into();
        let state = serde_json::from_value(serde_json::json!({
            "projects": [{"id": project, "path": "Editor", "chats": [&chat]}],
            "folders": [{"id": folder, "name": "Studio", "color": [125,190,255], "collapsed": true}],
        })).unwrap();
        let mut app = Aero::with_state(&ctx, state, None, None);
        let drag = |app: &mut Aero, target: &str| {
            let frame = sidebar_frame(&ctx, app, vec![]);
            let from = text_pos(&frame, "Editor").unwrap();
            sidebar_frame(&ctx, app, vec![egui::Event::PointerMoved(from), pointer(from, true)]);
            let dragging = sidebar_frame(&ctx, app, vec![egui::Event::PointerMoved(from + vec2(16.0, 0.0))]);
            let to = text_pos(&dragging, target).unwrap();
            sidebar_frame(&ctx, app, vec![egui::Event::PointerMoved(to)]);
            sidebar_frame(&ctx, app, vec![pointer(to, false)]);
            sidebar_frame(&ctx, app, vec![])
        };
        let moved = drag(&mut app, "Studio");
        assert_eq!(app.state.folder_for(project).unwrap().id, folder);
        assert!(text_pos(&moved, "Release notes").is_some());
        app.runtime.entry(chat.id).or_default().error = Some("Offline".into());
        let hidden = sidebar_click(&ctx, &mut app, text_pos(&moved, "Studio").unwrap());
        assert!(text_pos(&hidden, "Release notes").is_none());
        assert!(text_pos(&hidden, &char::from(Lucide::CircleX).to_string()).is_some());
        app.search = "studio".into();
        for history in [false, true] {
            app.history_open = history;
            let found = sidebar_frame(&ctx, &mut app, vec![]);
            assert!(text_pos(&found, "Release notes").is_some());
            assert!(app.state.folders[0].collapsed);
        }
        app.history_open = false;
        app.clear_sidebar_search();
        app.apply(Command::Select(project, chat.id));
        drag(&mut app, tr("Без папки", "No folder"));
        assert!(app.state.folder_for(project).is_none());
        assert_eq!(app.state.selected, Some(chat.id));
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

        let open_label = tr("Открыть проект…", "Open project…");
        let initial = sidebar_frame(&ctx, &mut app, Vec::new());
        assert!(text_pos(&initial, open_label).is_none());

        let menu = sidebar_click(&ctx, &mut app, pos2(8.0 + 228.0 - 16.0, 26.0));
        let open = text_pos(&menu, open_label).expect("folder button opens the project menu");
        let recent = text_pos(&menu, "Recent fixture").expect("closed project is in the menu");
        assert!(open.y < recent.y);

        let closed = sidebar_click(&ctx, &mut app, recent);
        assert!(text_pos(&closed, open_label).is_none());
        assert_eq!(app.state.active_project, Some(project));
        assert!(app.state.closed_projects.is_empty());
    }

    #[test]
    fn expanded_sidebar_has_a_fixed_width() {
        let ctx = Context::default();
        let mut app = Aero::with_state(&ctx, State::default(), None, None);
        let edge = pos2(287.0, 240.0);
        let moved = pos2(323.0, edge.y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![],
            vec![egui::Event::PointerMoved(edge)],
            vec![button(edge, true)],
            vec![egui::Event::PointerMoved(moved)],
            vec![button(moved, false)],
        ] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(680.0, 480.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.layout(ctx);
                    assert_eq!(ctx.available_rect().left(), 288.0);
                },
            );
            assert_ne!(output.platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal);
        }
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
                    if text.galley.text().ends_with(tr("Без проекта", "No project")))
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
    fn sidebar_archives_a_connecting_chat_and_restores_it_from_history() {
        let ctx = Context::default();
        let project_id = Uuid::new_v4();
        let mut chat = Chat::new(presets()[0].clone());
        chat.title = "Archive target".into();
        chat.updated -= 86400;
        let chat_id = chat.id;
        let mut newer = Chat::new(presets()[0].clone());
        newer.title = "Newer project chat".into();
        let state = State {
            projects: vec![
                Project {
                    id: project_id,
                    path: "fixture".into(),
                    collapsed: false,
                    last_chat: Some(chat_id),
                    chats: vec![chat],
                },
                Project {
                    id: Uuid::new_v4(),
                    path: "other fixture".into(),
                    collapsed: false,
                    last_chat: None,
                    chats: vec![newer],
                },
            ],
            active_project: Some(project_id),
            selected: Some(chat_id),
            ..Default::default()
        };
        let mut app = Aero::with_state(&ctx, state, None, None);
        app.runtime.entry(chat_id).or_default().connecting = true;
        let left = 8.0;
        let width = 228.0;
        let render = |app: &mut Aero, events| sidebar_frame(&ctx, app, events);
        let title_pos = |output: &egui::FullOutput| text_pos(output, "Archive target");
        let empty_pos = |output: &egui::FullOutput| {
            text_pos(output, tr("Нет активных чатов", "No active chats"))
        };
        let click = |app: &mut Aero, pos| sidebar_click(&ctx, app, pos);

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
        let older = title_pos(&history).expect("archived chat is in history");
        let newer = text_pos(&history, "Newer project chat").expect("newer chat is in history");
        assert!(newer.y < older.y);

        let filter = text_pos(&history, tr("Архив", "Archive")).expect("archive filter is visible");
        let filtered = click(&mut app, filter);
        assert!(app.archive_only);
        assert!(text_pos(&filtered, "Newer project chat").is_none());
        assert!(title_pos(&filtered).is_some());

        app.focus_sidebar_search();
        render(&mut app, Vec::new());
        let unmatched = render(&mut app, vec![egui::Event::Text("unmatched query".into())]);
        assert!(title_pos(&unmatched).is_none());
        let cleared = render(
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let title = title_pos(&cleared).expect("clearing search keeps the archive filter");
        click(&mut app, title);
        assert!(!app.history_open);
        assert_eq!(app.state.selected, Some(chat_id));
        assert!(!app.state.projects[0].chats[0].archived);
    }
}

pub fn primary_button(ui: &mut Ui, kind: Icon, enabled: bool, label: &str) -> Response {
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
        let resting = if matches!(kind, Icon::Stop) { red_color() } else { mint() };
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
        kind,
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
