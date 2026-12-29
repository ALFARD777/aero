use super::chrome::{
    Icon, glyph, line_color, mint, popup_chevron, popup_open, quiet_color, red_color, semibold,
    text_color, well_color,
};
use eframe::egui::{
    self, Align, Color32, Frame, Id, Key, Layout, Margin, Modifiers, Popup, Rect, RectAlign,
    Response, Sense, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

const INSET: i8 = 10;
pub(super) const ROW_HEIGHT: f32 = 34.0;

pub(super) enum Placement {
    Context,
    Above,
    Below,
}

pub(super) fn style(style: &mut egui::Style) {
    style.visuals.window_fill = well_color();
    style.visuals.menu_corner_radius = 12.into();
    if !style.visuals.dark_mode {
        style.visuals.popup_shadow.color = Color32::from_black_alpha(42);
    }
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.item_spacing = vec2(8.0, 2.0);
    style.spacing.button_padding = vec2(8.0, 4.0);
    style.spacing.interact_size.y = 28.0;
}

pub(super) fn context_key(trigger: &Response) -> bool {
    trigger.has_focus()
        && trigger
            .ctx
            .input(|i| i.modifiers.matches_exact(Modifiers::SHIFT) && i.key_pressed(Key::F10))
}

pub(super) fn picker(ui: &mut Ui, button: egui::Button<'_>, open: Option<bool>) -> Response {
    let output = button
        .right_text(egui::Atom::custom(ui.id().with("picker-arrow"), vec2(12.0, 12.0)))
        .atom_ui(ui);
    for (_, rect) in output.custom_rects() {
        popup_chevron(
            ui,
            &output.response,
            rect.center(),
            ui.style().interact(&output.response).text_color(),
            open.unwrap_or_else(|| popup_open(&output.response)),
        );
    }
    output.response
}

pub(super) fn surface<R>(
    popup: Popup<'_>,
    width: f32,
    contents: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let viewport = popup.ctx().content_rect();
    let width = width.min(viewport.width() - 16.0).max(1.0);
    let room = match popup.get_anchor() {
        egui::PopupAnchor::ParentRect(rect) => {
            (rect.top() - viewport.top()).max(viewport.bottom() - rect.bottom())
        }
        _ => viewport.height(),
    };
    popup
        .width(width)
        .style(style)
        .layout(Layout::top_down(Align::Min))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            // Arrow keys also edit line numbers and search results. Keep egui's
            // spatial navigation from moving focus behind the popup afterwards.
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            // A reused Area otherwise starts with its previous content size.
            ui.set_width((width - Frame::popup(ui.style()).total_margin().sum().x).max(1.0));
            ui.set_max_height((room - 30.0).clamp(64.0, 344.0));
            contents(ui)
        })
}

pub(super) fn show<R>(
    trigger: &Response,
    placement: Placement,
    width: f32,
    contents: impl FnOnce(&mut Menu<'_>) -> R,
) -> Option<R> {
    let ctx = &trigger.ctx;
    let context = matches!(placement, Placement::Context);
    let keyboard = if context {
        context_key(trigger)
    } else {
        trigger.clicked() && !trigger.clicked_by(egui::PointerButton::Primary)
    };
    let opening = if context { trigger.secondary_clicked() || keyboard } else { trigger.clicked() };
    if !trigger.enabled() || (!opening && !popup_open(trigger)) {
        return None;
    }
    let popup = match placement {
        Placement::Context => {
            let popup = Popup::context_menu(trigger);
            if keyboard {
                Popup::open_id(ctx, popup.get_id());
            }
            // Keyboard-opened menus have no saved pointer position.
            if !trigger.secondary_clicked() && Popup::position_of_id(ctx, popup.get_id()).is_none()
            {
                popup.anchor(trigger)
            } else {
                popup
            }
        }
        Placement::Above => Popup::menu(trigger).align(RectAlign::TOP_START),
        Placement::Below => Popup::menu(trigger),
    };
    let popup = popup.gap(if context { 3.0 } else { 6.0 });
    let output = surface(popup, width, |ui| {
        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, true]);
        if opening {
            trigger.surrender_focus();
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll
            .show(ui, |ui| {
                let mut menu = Menu { ui, targets: Vec::new(), checked: None };
                let result = contents(&mut menu);
                menu.navigate(opening, keyboard);
                result
            })
            .inner
    })?;
    if output.response.should_close() && !ctx.input(|i| i.pointer.any_click()) {
        trigger.request_focus();
    }
    Some(output.inner)
}

pub(super) struct Menu<'a> {
    pub ui: &'a mut Ui,
    targets: Vec<(Id, Rect)>,
    checked: Option<usize>,
}

impl Menu<'_> {
    pub fn add(&mut self, entry: Entry<'_>) -> Response {
        self.add_enabled(true, entry)
    }

    pub fn add_enabled(&mut self, enabled: bool, entry: Entry<'_>) -> Response {
        if enabled && matches!(entry.kind, Kind::Choice(true)) && self.checked.is_none() {
            self.checked = Some(self.targets.len());
        }
        let response = self.ui.add_enabled(enabled, entry);
        if enabled {
            self.track(&response);
        }
        if response.clicked() {
            self.ui.close();
        }
        response
    }

    pub fn track(&mut self, response: &Response) {
        self.targets.push((response.id, response.rect));
    }

    fn navigate(&self, opening: bool, keyboard: bool) {
        let count = self.targets.len();
        if count == 0 || self.ui.should_close() {
            return;
        }
        let (down, up) = self.ui.input_mut(|i| {
            let tab = i.key_pressed(Key::Tab);
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown) || (tab && !i.modifiers.shift),
                i.consume_key(Modifiers::NONE, Key::ArrowUp) || (tab && i.modifiers.shift),
            )
        });
        if !opening && !down && !up {
            return;
        }
        let focused = self.ui.memory(|m| m.focused());
        let current = self.targets.iter().position(|(id, _)| Some(*id) == focused);
        let next = if opening {
            self.checked.unwrap_or(0)
        } else if up {
            current.map_or(count - 1, |i| (i + count - 1) % count)
        } else {
            current.map_or(0, |i| (i + 1) % count)
        };
        let (id, rect) = self.targets[next];
        if !opening || keyboard {
            self.ui.memory_mut(|m| m.request_focus(id));
        }
        self.ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        self.ui.ctx().request_repaint();
    }

    pub fn inset<R>(&mut self, contents: impl FnOnce(&mut Ui) -> R) -> R {
        Frame::new().inner_margin(Margin::symmetric(INSET, 5)).show(self.ui, contents).inner
    }

    pub fn heading(&mut self, label: &str) {
        self.inset(|ui| {
            ui.add(
                egui::Label::new(semibold(label).size(12.0).color(quiet_color()))
                    .selectable(false)
                    .truncate(),
            );
        });
    }

    pub fn separator(&mut self) {
        let (rect, _) =
            self.ui.allocate_exact_size(vec2(self.ui.available_width(), 7.0), Sense::hover());
        let inset = f32::from(INSET);
        self.ui.painter().hline(
            rect.left() + inset..=rect.right() - inset,
            rect.center().y,
            (1.0, line_color()),
        );
    }
}

enum Kind {
    Action,
    Choice(bool),
    Toggle(bool),
}

pub(super) struct Entry<'a> {
    label: &'a str,
    icon: Option<Icon>,
    kind: Kind,
    shortcut: Option<&'a str>,
}

pub(super) fn action(icon: Icon, label: &str) -> Entry<'_> {
    Entry { label, icon: Some(icon), kind: Kind::Action, shortcut: None }
}

pub(super) fn choice(selected: bool, label: &str) -> Entry<'_> {
    Entry { label, icon: None, kind: Kind::Choice(selected), shortcut: None }
}

pub(super) fn toggle(checked: bool, label: &str) -> Entry<'_> {
    Entry { label, icon: None, kind: Kind::Toggle(checked), shortcut: None }
}

impl<'a> Entry<'a> {
    pub fn checked(mut self, selected: bool) -> Self {
        self.kind = Kind::Choice(selected);
        self
    }

    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    // Search results leave keyboard focus in the filter field.
    pub fn draw(self, ui: &mut Ui, search_highlight: Option<bool>) -> Response {
        let sense = if search_highlight.is_some() {
            Sense::click().difference(Sense::focusable_noninteractive())
        } else {
            Sense::click()
        };
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), sense);
        response.widget_info(|| match self.kind {
            Kind::Action => WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), self.label),
            Kind::Choice(selected) => WidgetInfo::selected(
                WidgetType::SelectableLabel,
                ui.is_enabled(),
                selected,
                self.label,
            ),
            Kind::Toggle(checked) => {
                WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), checked, self.label)
            }
        });
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let danger = matches!(self.icon, Some(Icon::Trash));
        let focused = search_highlight.unwrap_or_else(|| response.has_focus());
        let pressed = response.is_pointer_button_down_on();
        let lit = response.hovered() || focused || pressed;
        let ink = if danger { red_color() } else { text_color() };
        if lit {
            let fill = well_color().lerp_to_gamma(ink, if pressed { 0.16 } else { 0.09 });
            ui.painter().rect_filled(rect, 7, fill);
        }
        if focused {
            ui.painter().rect_stroke(
                rect,
                7,
                Stroke::new(1.0_f32, mint()),
                egui::StrokeKind::Inside,
            );
        }
        let y = rect.center().y;
        let mut left = rect.left() + f32::from(INSET);
        let mut right = rect.right() - f32::from(INSET);
        if let Some(icon) = self.icon {
            glyph(
                ui,
                icon,
                pos2(left + 8.0, y),
                16.0,
                if danger || lit { ink } else { quiet_color() },
            );
            left += 26.0;
        }
        let mark = pos2(right - 8.0, y);
        match self.kind {
            Kind::Action => {}
            Kind::Choice(selected) => {
                if selected {
                    glyph(ui, Icon::Check, mark, 16.0, mint());
                }
                right -= 24.0;
            }
            Kind::Toggle(checked) => {
                let square = Rect::from_center_size(mark, vec2(16.0, 16.0));
                if checked {
                    ui.painter().rect_filled(square, 4, mint());
                    glyph(ui, Icon::Check, mark, 14.0, well_color());
                } else {
                    ui.painter().rect_stroke(
                        square,
                        4,
                        (1.0, quiet_color()),
                        egui::StrokeKind::Inside,
                    );
                }
                right -= 24.0;
            }
        }
        let text = egui::WidgetText::from(self.label).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (right - left).max(1.0),
            egui::TextStyle::Button,
        );
        if let Some(shortcut) = self.shortcut {
            let hint = ui.painter().layout_no_wrap(
                shortcut.into(),
                egui::FontId::proportional(11.5),
                quiet_color(),
            );
            if text.size().x + 12.0 + hint.size().x <= right - left {
                right -= hint.size().x;
                ui.painter().galley(pos2(right, y - hint.size().y * 0.5), hint, quiet_color());
            }
        }
        let elided = text.elided;
        ui.painter().galley(pos2(left, y - text.size().y * 0.5), text, ink);
        if elided { response.on_hover_text(self.label) } else { response }
    }
}

impl egui::Widget for Entry<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.draw(ui, None)
    }
}
