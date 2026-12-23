//! Brand colors and the dark egui theme built from them.

use eframe::egui::{
    self, Button, Color32, CornerRadius, FontId, Response, RichText, Role, Sense, Stroke,
    TextStyle, Ui, WidgetInfo, style::ScrollFadeStyle, style::WidgetVisuals,
    widget_style::WidgetState,
};

use crate::fonts;

/// Means: active, selected, or the main action. Nothing else is blue.
const BLUE: Color32 = Color32::from_rgb(0x3d, 0x7b, 0xff);
const ORANGE: Color32 = Color32::from_rgb(0xff, 0x6a, 0x3d);
const YELLOW: Color32 = Color32::from_rgb(0xff, 0xc5, 0x31);
/// `BLUE` darkened until white text is readable on it: the main button.
const PRIMARY: Color32 = Color32::from_rgb(0x2f, 0x6b, 0xf0);
const PRIMARY_HOVERED: Color32 = Color32::from_rgb(0x2a, 0x60, 0xd8);
const PRIMARY_PRESSED: Color32 = Color32::from_rgb(0x24, 0x53, 0xbc);
/// The main button while it cannot be used, and its text.
const PRIMARY_DISABLED: Color32 = Color32::from_rgb(0x1f, 0x3a, 0x78);
const ON_PRIMARY_DISABLED: Color32 = Color32::from_rgb(0xb4, 0xc2, 0xe2);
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
const OUTLINE_HOVERED: Color32 = Color32::from_rgb(0x5c, 0x6a, 0x8c);
/// Outline of a box that is not ticked and a circle that is not chosen. Nothing else shows where
/// they are, so it is clearer than other outlines.
const BOX_OUTLINE: Color32 = Color32::from_rgb(0x75, 0x83, 0xa6);
const BOX_OUTLINE_HOVERED: Color32 = Color32::from_rgb(0x82, 0x90, 0xb3);
const TEXT: Color32 = Color32::from_rgb(0xd7, 0xdc, 0xea);
const TEXT_WEAK: Color32 = Color32::from_rgb(0x9d, 0xa9, 0xc4);
/// `ORANGE` lightened until it is readable on a button that is pointed at or pressed.
const PROBLEM_RAISED: Color32 = Color32::from_rgb(0xff, 0x7f, 0x59);
/// `BLUE` lightened until it is readable as text.
const LINK: Color32 = Color32::from_rgb(0x6f, 0x9d, 0xff);

/// Fills of the items on the timeline. They tell the kinds apart and mean nothing else, so they
/// stay away from the blue, orange and yellow of the brand.
pub const VIDEO: Color32 = Color32::from_rgb(0x27, 0x34, 0x4a);
pub const TEXTS: Color32 = Color32::from_rgb(0x37, 0x2c, 0x57);
pub const MUSIC: Color32 = Color32::from_rgb(0x16, 0x38, 0x39);
pub const VOICE: Color32 = Color32::from_rgb(0x49, 0x28, 0x40);

/// Space between and inside the cards, in points.
pub const GAP: i8 = 16;
pub const CARD_RADIUS: CornerRadius = CornerRadius::same(12);
/// Height of buttons, sliders and text fields, in points.
pub const CONTROL_HEIGHT: f32 = 28.0;
/// How visible controls are that cannot be used right now. Their text stays readable.
const DISABLED_OPACITY: f32 = 0.6;

/// Makes the brand theme the only one, whatever the system theme is.
pub fn apply(ctx: &egui::Context) {
    fonts::install(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals());
    ctx.all_styles_mut(|style| {
        for (text, size) in [
            (TextStyle::Small, 12.5),
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
        ] {
            style.text_styles.insert(text, FontId::proportional(size));
        }
        let title = FontId::new(17.0, fonts::semibold());
        style.text_styles.insert(TextStyle::Heading, title);
        style.spacing.interact_size.y = CONTROL_HEIGHT;
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.icon_spacing = 7.0;
        // Text next to a control should not start a selection when it is dragged.
        style.interaction.selectable_labels = false;
    });
}

/// Name of a part of the settings: as large as the other text, but heavier.
pub fn section(name: impl Into<String>) -> RichText {
    RichText::new(name).font(FontId::new(14.0, fonts::semibold()))
}

/// Fill of an item on the timeline, lighter while it is pointed at.
pub fn item_fill(color: Color32, is_hovered: bool) -> Color32 {
    if is_hovered {
        color.lerp_to_gamma(Color32::WHITE, 0.05)
    } else {
        color
    }
}

/// A line over the picture, from the bottom up. Its dark edges keep it visible on every color.
pub fn over_picture(width: f32, is_selected: bool) -> [Stroke; 2] {
    let color = if is_selected { BLUE } else { Color32::WHITE };
    let edges = STAGE.gamma_multiply(0.8);
    [Stroke::new(width + 2.0, edges), Stroke::new(width, color)]
}

/// The one filled button of the window. Only its style sets it apart, not its size.
pub fn primary_button(ui: &mut Ui, enabled: bool, name: &str) -> Response {
    ui.scope(|ui| {
        if enabled {
            fill_blue(ui);
        } else {
            let widgets = &mut ui.visuals_mut().widgets;
            let fill = PRIMARY_DISABLED;
            paint(&mut widgets.inactive, fill, fill, ON_PRIMARY_DISABLED);
            // Has colors of its own instead of fading, which would make it hard to read.
            let opacity = ui.opacity();
            ui.disable();
            ui.set_opacity(opacity);
        }
        ui.add(Button::new(name))
    })
    .inner
}

/// Width of a button with this name.
pub fn button_width(ui: &Ui, name: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap(name.to_owned(), font, Color32::WHITE);
    text.size().x + 2.0 * ui.spacing().button_padding.x
}

/// Height of a progress bar, in points.
const BAR_HEIGHT: f32 = 6.0;

/// A bar as wide as the space. Without a `share` of 0 to 1 a piece of it moves along.
pub fn progress_bar(ui: &mut Ui, share: Option<f32>, name: &str) -> Response {
    /// Length of the moving piece, and the seconds it needs for its way.
    const PIECE: f32 = 0.25;
    const TIME: f64 = 1.6;
    let size = egui::vec2(ui.available_width(), BAR_HEIGHT);
    let (rail, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ProgressIndicator, ui.is_enabled(), name);
        info.value = share.map(|share| f64::from((share * 100.0).floor()));
        info
    });
    let (start, end) = share.map_or_else(
        || {
            let way = (ui.input(|input| input.time) / TIME).fract() as f32;
            let start = way * (1.0 + PIECE) - PIECE;
            (start.max(0.0), (start + PIECE).min(1.0))
        },
        |share| (0.0, share.clamp(0.0, 1.0)),
    );
    let round = BAR_HEIGHT / 2.0;
    ui.painter().rect_filled(rail, round, CONTROL);
    if end > start {
        let x = |share: f32| rail.left() + share * rail.width();
        // Never narrower than its round ends.
        let right = x(end).max((x(start) + BAR_HEIGHT).min(rail.right()));
        let left = x(start).min(right - BAR_HEIGHT);
        let fill = egui::Rect::from_x_y_ranges(left..=right, rail.y_range());
        ui.painter().rect_filled(fill, round, BLUE);
    }
    response
}

/// A button without a frame, for something that is rarely needed.
pub fn quiet_button(name: &str) -> Button<'_> {
    Button::new(name).frame_when_inactive(false)
}

/// Makes the filled part of sliders stand out from the rail.
pub fn fill_sliders(ui: &mut Ui) {
    ui.visuals_mut().selection.bg_fill = BLUE;
}

/// Height of the part at the edge of a list that fades out when there is more.
pub const FADE: f32 = 28.0;

/// The only sign that a list goes on, so it has to be clear.
pub fn fade_edges(ui: &mut Ui) {
    ui.spacing_mut().scroll.fade = ScrollFadeStyle {
        strength: 1.0,
        size: FADE,
    };
}

/// Blue controls: the main button, and the circle or box of a chosen option.
pub fn fill_blue(ui: &mut Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    paint(&mut widgets.inactive, PRIMARY, PRIMARY, Color32::WHITE);
    let hovered = PRIMARY_HOVERED;
    paint(&mut widgets.hovered, hovered, hovered, Color32::WHITE);
    // The outline shows where the keyboard is.
    let pressed = PRIMARY_PRESSED;
    paint(&mut widgets.active, pressed, Color32::WHITE, Color32::WHITE);
}

/// The look of a box or circle, for the part of the interface that contains only it.
pub fn mark_choice(ui: &mut Ui, is_chosen: bool) {
    if is_chosen {
        fill_blue(ui);
    } else {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_stroke.color = BOX_OUTLINE;
        widgets.hovered.bg_stroke.color = BOX_OUTLINE_HOVERED;
    }
}

/// A box to tick; blue once it is.
pub fn switch(ui: &mut Ui, is_on: &mut bool, name: &str) -> Response {
    ui.scope(|ui| {
        mark_choice(ui, *is_on);
        ui.checkbox(is_on, name)
    })
    .inner
}

/// The frame of a dialog, with as much room inside as the cards have.
pub fn dialog(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style())
        .inner_margin(GAP)
        .corner_radius(CARD_RADIUS)
}

/// How the title of a part of the settings looks: plain text until it is pointed at or has the
/// keyboard.
pub fn title_visuals(ui: &Ui, title: &Response) -> WidgetVisuals {
    let mut visuals = *ui.style().interact(title);
    if title.widget_state() == WidgetState::Inactive {
        paint(
            &mut visuals,
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            TEXT,
        );
    }
    visuals
}

/// Color of a title that says that something is wrong, on the frame of [`title_visuals`].
pub fn problem_color(title: &Response) -> Color32 {
    if title.widget_state() == WidgetState::Inactive {
        ORANGE
    } else {
        PROBLEM_RAISED
    }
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
    visuals.disabled_alpha = DISABLED_OPACITY;
    visuals.hyperlink_color = LINK;
    visuals.warn_fg_color = YELLOW;
    visuals.error_fg_color = ORANGE;
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke = Stroke::new(1.5, Color32::WHITE);

    let widgets = &mut visuals.widgets;
    paint(&mut widgets.noninteractive, GROUND, OUTLINE, TEXT);
    paint(&mut widgets.inactive, CONTROL, OUTLINE, TEXT);
    paint(
        &mut widgets.hovered,
        CONTROL_HOVERED,
        OUTLINE_HOVERED,
        Color32::WHITE,
    );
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
pub mod tests {
    use super::*;
    use crate::screen::Screen;

    /// Lowest contrast that WCAG AA accepts for normal text.
    pub const READABLE: f32 = 4.5;

    /// Lowest contrast that WCAG accepts for the parts of a control.
    pub const VISIBLE: f32 = 3.0;

    fn luminance(color: Color32) -> f32 {
        let linear = egui::Rgba::from(color);
        0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b()
    }

    pub fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn assert_readable(name: &str, text: Color32, fill: Color32) {
        let contrast = contrast(text, fill);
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

    #[test]
    fn items_on_the_timeline_are_readable() {
        let visuals = visuals();
        for color in [VIDEO, TEXTS, MUSIC, VOICE] {
            for is_hovered in [false, true] {
                let fill = item_fill(color, is_hovered);
                assert_readable("item", visuals.text_color(), fill);
                assert_readable("details", visuals.weak_text_color(), fill);
                assert_readable("missing", visuals.warn_fg_color, fill);
            }
            assert_ne!(color, SELECTED);
        }
    }

    #[test]
    fn the_main_button_is_readable_in_every_state() {
        for fill in [PRIMARY, PRIMARY_HOVERED, PRIMARY_PRESSED] {
            assert_readable("main button", Color32::WHITE, fill);
        }
        assert_readable("main button", ON_PRIMARY_DISABLED, PRIMARY_DISABLED);
    }

    #[test]
    fn controls_that_cannot_be_used_are_still_readable() {
        for ground in [BACKDROP, GROUND, STAGE] {
            // The way the graphics card mixes them.
            let fill = ground.blend(CONTROL.gamma_multiply(DISABLED_OPACITY));
            let text = fill.blend(TEXT.gamma_multiply(DISABLED_OPACITY));
            assert_readable("disabled", text, fill);
        }
    }

    #[test]
    fn a_box_that_is_not_ticked_is_visible() {
        let mut screen = Screen::new(false, |is_on, ui| {
            switch(ui, is_on, "Kutu");
        });
        let place = screen.bounds("Kutu");
        for is_hovered in [false, true] {
            if is_hovered {
                screen.frame(vec![egui::Event::PointerMoved(place.center())]);
                screen.frame(vec![]);
            }
            let shapes = screen.shapes().iter().map(|shape| &shape.shape);
            let boxes: Vec<_> = shapes
                .filter_map(|shape| match shape {
                    egui::Shape::Rect(rect) if rect.stroke.width > 0.0 => Some(rect),
                    _ => None,
                })
                .collect();
            assert_eq!(boxes.len(), 1);
            for behind in [STAGE, boxes[0].fill] {
                let contrast = contrast(boxes[0].stroke.color, behind);
                assert!(
                    contrast >= VISIBLE,
                    "{is_hovered} {behind:?}: {contrast:.2}"
                );
            }
        }
    }

    #[test]
    fn lines_over_the_picture_are_visible_on_every_color() {
        for is_selected in [false, true] {
            let [_, line] = over_picture(1.0, is_selected);
            let contrast = contrast(line.color, STAGE);
            assert!(contrast >= VISIBLE, "{is_selected}: {contrast:.2}");
        }
    }

    #[test]
    fn the_filled_part_of_a_slider_is_visible() {
        for behind in [CONTROL, GROUND] {
            let contrast = contrast(BLUE, behind);
            assert!(contrast >= VISIBLE, "{behind:?}: {contrast:.2}");
        }
    }
}
