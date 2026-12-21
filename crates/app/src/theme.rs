//! Brand colors and the dark egui theme built from them.

use eframe::egui::{self, Color32, CornerRadius, FontId, Stroke, TextStyle, style::WidgetVisuals};

const BLUE: Color32 = Color32::from_rgb(0x3d, 0x7b, 0xff);
const ORANGE: Color32 = Color32::from_rgb(0xff, 0x6a, 0x3d);
const YELLOW: Color32 = Color32::from_rgb(0xff, 0xc5, 0x31);
/// Brand ground color: cards and dialogs.
pub const GROUND: Color32 = Color32::from_rgb(0x1b, 0x21, 0x30);

/// Window background behind the cards.
pub const BACKDROP: Color32 = Color32::from_rgb(0x12, 0x17, 0x22);
/// Darkest tone: behind the preview and inside text fields.
pub const STAGE: Color32 = Color32::from_rgb(0x0c, 0x10, 0x1a);
const CONTROL: Color32 = Color32::from_rgb(0x25, 0x2d, 0x40);
const CONTROL_HOVERED: Color32 = Color32::from_rgb(0x2e, 0x38, 0x50);
/// Blue-tinted fill for selected items. White text is hard to read on `BLUE` itself.
const SELECTED: Color32 = Color32::from_rgb(0x22, 0x30, 0x4f);
const OUTLINE: Color32 = Color32::from_rgb(0x38, 0x43, 0x5e);
const TEXT: Color32 = Color32::from_rgb(0xd7, 0xdc, 0xea);
const TEXT_WEAK: Color32 = Color32::from_rgb(0x9d, 0xa9, 0xc4);
/// `BLUE` lightened until it is readable as text.
const LINK: Color32 = Color32::from_rgb(0x6f, 0x9d, 0xff);

/// Space between and inside the cards, in points.
pub const GAP: i8 = 20;
pub const CARD_RADIUS: CornerRadius = CornerRadius::same(12);
/// Height of buttons, sliders and text fields, in points.
pub const CONTROL_HEIGHT: f32 = 26.0;

/// Makes the brand theme the only one, whatever the system theme is.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals());
    ctx.all_styles_mut(|style| {
        for (text, size) in [
            (TextStyle::Small, 12.5),
            (TextStyle::Body, 14.5),
            (TextStyle::Button, 14.5),
        ] {
            style.text_styles.insert(text, FontId::proportional(size));
        }
        style.spacing.interact_size.y = CONTROL_HEIGHT;
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        // Text next to a control should not start a selection when it is dragged.
        style.interaction.selectable_labels = false;
    });
}

fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = BACKDROP;
    visuals.window_fill = GROUND;
    visuals.window_stroke = Stroke::new(1.0, OUTLINE);
    visuals.window_corner_radius = CARD_RADIUS;
    visuals.extreme_bg_color = STAGE;
    visuals.faint_bg_color = CONTROL;
    visuals.code.bg_color = CONTROL;

    visuals.weak_text_color = Some(TEXT_WEAK);
    visuals.hyperlink_color = LINK;
    visuals.warn_fg_color = YELLOW;
    visuals.error_fg_color = ORANGE;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.5, Color32::WHITE);

    let widgets = &mut visuals.widgets;
    paint(&mut widgets.noninteractive, GROUND, OUTLINE, TEXT);
    paint(&mut widgets.inactive, CONTROL, OUTLINE, TEXT);
    paint(&mut widgets.hovered, CONTROL_HOVERED, BLUE, Color32::WHITE);
    paint(&mut widgets.active, SELECTED, BLUE, Color32::WHITE);
    paint(&mut widgets.open, SELECTED, BLUE, Color32::WHITE);
    visuals
}

fn paint(widget: &mut WidgetVisuals, fill: Color32, outline: Color32, text: Color32) {
    widget.bg_fill = fill;
    widget.weak_bg_fill = fill;
    widget.bg_stroke = Stroke::new(1.0, outline);
    widget.fg_stroke.color = text;
    widget.corner_radius = CornerRadius::same(8);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lowest contrast that WCAG AA accepts for normal text.
    const READABLE: f32 = 4.5;

    fn luminance(color: Color32) -> f32 {
        let linear = egui::Rgba::from(color);
        0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
    }

    fn assert_readable(name: &str, text: Color32, fill: Color32) {
        let contrast = (luminance(text) + 0.05) / (luminance(fill) + 0.05);
        assert!(contrast >= READABLE, "{name} on {fill:?}: {contrast:.2}");
    }

    #[test]
    fn text_is_readable_on_every_background() {
        let visuals = visuals();
        for fill in [BACKDROP, GROUND, STAGE] {
            assert_readable("text", visuals.text_color(), fill);
            assert_readable("weak text", visuals.weak_text_color(), fill);
            assert_readable("link", visuals.hyperlink_color, fill);
            assert_readable("warning", visuals.warn_fg_color, fill);
            assert_readable("error", visuals.error_fg_color, fill);
        }
        let selection = &visuals.selection;
        assert_readable("selection", selection.stroke.color, selection.bg_fill);
        let widgets = &visuals.widgets;
        for widget in [
            &widgets.noninteractive,
            &widgets.inactive,
            &widgets.hovered,
            &widgets.active,
            &widgets.open,
        ] {
            assert_readable("widget", widget.text_color(), widget.bg_fill);
            assert_readable("widget", widget.text_color(), widget.weak_bg_fill);
            assert_readable("weak text", visuals.weak_text_color(), widget.bg_fill);
        }
    }
}
