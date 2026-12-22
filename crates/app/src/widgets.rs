//! Rows of settings that every screen uses: a name with a slider, a menu or a few choices.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, ComboBox, DragValue, RichText, Slider, SliderClamping, TextStyle,
    scroll_area::ScrollBarVisibility, text::LayoutJob,
};

use crate::{panel::unit::Unit, theme};

/// What a setting is called, and a plain sentence for the tooltip.
#[derive(Debug, Clone, Copy)]
pub struct Label {
    pub name: &'static str,
    pub help: &'static str,
}

/// Column of the names to the left of sliders and menus.
pub const NAME_WIDTH: f32 = 128.0;
/// Shorter sliders are too coarse; then the names move above.
pub const SHORTEST_SLIDER: f32 = 80.0;
/// Width of the box with the number next to a slider.
pub const NUMBER_WIDTH: f32 = 96.0;
/// More options than this open as a menu, so that the list of settings stays short.
const MOST_IN_VIEW: usize = 4;
/// Height of such a menu before it scrolls.
const MENU_HEIGHT: f32 = 380.0;

/// Space between the frame of a title and what is in it. The frame reaches into the margin of the
/// list, so that the title still starts where the names below it start.
pub const TITLE_PADDING: f32 = 8.0;

/// A list that scrolls without showing a bar. Its edges fade out where it goes on.
pub fn scrolling(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    theme::fade_edges(ui);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            // The frames of the titles reach into this margin and fade as well.
            let mut content = egui::Frame::new();
            content.inner_margin = egui::Margin::symmetric(TITLE_PADDING as i8, 0);
            content.inner_margin.bottom = theme::GAP;
            content.show(ui, add);
        });
}

/// Something the user has to know, in a frame, with a button below. Whether that was clicked.
pub fn notice(ui: &mut egui::Ui, text: &str, button: egui::Button<'_>) -> bool {
    let color = ui.visuals().warn_fg_color;
    let shown = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, color))
        .corner_radius(8)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(color));
            ui.add(button).clicked()
        });
    ui.add_space(6.0);
    shown.inner
}

/// Brings a widget that just got the keyboard into view, out of the faded edge.
pub fn follow_focus(ui: &egui::Ui, response: &egui::Response) {
    if response.gained_focus() {
        let area = response.rect.expand2(egui::vec2(0.0, theme::FADE));
        ui.scroll_to_rect(area, None);
    }
}

/// Name of the setting, with the explanation on hovering.
pub fn name(ui: &mut egui::Ui, label: Label) -> egui::Response {
    ui.label(label.name).on_hover_text(label.help)
}

/// The name to the left of a control, as wide as all the others. A long one takes two lines.
pub fn name_column(ui: &mut egui::Ui, label: Label) -> egui::Response {
    let font = TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let text = label.name.to_owned();
    let text = ui.painter().layout(text, font, color, NAME_WIDTH);
    let label = if text.rows.len() > 1 {
        ui.label(text).on_hover_text(label.help)
    } else {
        name(ui, label)
    };
    ui.add_space(NAME_WIDTH - label.rect.width());
    label
}

/// Whether name, slider and number fit into one line.
fn fits_one_line(ui: &egui::Ui) -> bool {
    let gaps = 2.0 * ui.spacing().item_spacing.x;
    NAME_WIDTH + SHORTEST_SLIDER + NUMBER_WIDTH + gaps <= ui.available_width()
}

/// How a number is shown.
#[derive(Debug, Clone, Copy)]
pub struct Number {
    pub label: Label,
    pub unit: Unit,
    /// Whether small values need as much of the slider as large ones: from 10 to 100 it is as far
    /// as from 1000 to 10,000.
    pub is_logarithmic: bool,
}

/// A slider with a box to type in. Returns the new stored value when the user changed it.
pub fn number(
    ui: &mut egui::Ui,
    what: Number,
    stored: f64,
    range: RangeInclusive<f64>,
) -> Option<f64> {
    let Number { label, unit, .. } = what;
    let old = unit.show(stored);
    let mut shown = old;
    let (start, end) = (unit.show(*range.start()), unit.show(*range.end()));
    // A value that no longer fits stays until the user changes it.
    let reach = start.min(old)..=end.max(old);

    let one_line = fits_one_line(ui);
    let label_above = (!one_line).then(|| name(ui, label));
    ui.horizontal(|ui| {
        let name = label_above.unwrap_or_else(|| name_column(ui, label));
        let rail = ui.available_width() - NUMBER_WIDTH - ui.spacing().item_spacing.x;
        let rail = rail.max(SHORTEST_SLIDER);
        let slider = ui
            .scope(|ui| {
                theme::fill_sliders(ui);
                ui.spacing_mut().slider_width = rail;
                ui.add(
                    Slider::new(&mut shown, reach.clone())
                        .show_value(false)
                        .clamping(SliderClamping::Edits)
                        .logarithmic(what.is_logarithmic)
                        .max_decimals(unit.decimals())
                        .trailing_fill(true),
                )
            })
            .inner;
        let speed = if what.is_logarithmic {
            old / f64::from(rail)
        } else {
            (reach.end() - reach.start()) / f64::from(rail)
        };
        let number = ui.add(
            DragValue::new(&mut shown)
                .min_size(egui::vec2(NUMBER_WIDTH, theme::CONTROL_HEIGHT))
                .range(reach)
                .clamp_existing_to_range(false)
                .speed(speed)
                .max_decimals(unit.decimals())
                .custom_formatter(move |shown, _| unit.format(shown))
                .custom_parser(move |text| unit.parse(text))
                // While "1000" is typed, "1" and "10" are not meant yet.
                .update_while_editing(false),
        );
        for part in [slider, number] {
            let part = part.labelled_by(name.id).on_hover_text(label.help);
            follow_focus(ui, &part);
        }
    });

    // Leaving the box unchanged must not round the value to what the box shows.
    if unit.format(shown) == unit.format(old) {
        return None;
    }
    Some(unit.store(shown).clamp(*range.start(), *range.end()))
}

/// An option with its name and a sentence about it.
pub struct Item<T> {
    pub value: T,
    pub name: &'static str,
    pub description: String,
}

impl<T> Item<T> {
    pub fn new(value: T, name: &'static str, description: impl Into<String>) -> Self {
        Self {
            value,
            name,
            description: description.into(),
        }
    }
}

/// Buttons of the same width in one frame. Returns the one that was clicked. `group` tells
/// screen readers what is chosen here, unless the options say it themselves.
pub fn segments<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    width: f32,
    group: Option<&str>,
    chosen: Option<T>,
    options: &[(T, &str)],
) -> Option<T> {
    let size = egui::vec2(width, theme::CONTROL_HEIGHT);
    let (rail, frame) = ui.allocate_exact_size(size, egui::Sense::hover());
    let look = ui.visuals().widgets.inactive;
    let inside = egui::StrokeKind::Inside;
    ui.painter().rect(
        rail,
        look.corner_radius,
        look.weak_bg_fill,
        look.bg_stroke,
        inside,
    );
    let mut clicked = None;
    for (index, (value, text)) in options.iter().enumerate() {
        let x = |index: usize| rail.left() + rail.width() * index as f32 / options.len() as f32;
        let part = egui::Rect::from_x_y_ranges(x(index)..=x(index + 1), rail.y_range());
        let response = ui.interact(part, frame.id.with(index), egui::Sense::click());
        let is_chosen = chosen == Some(*value);
        response.widget_info(|| {
            let name = group.map_or_else(|| (*text).to_owned(), |group| format!("{group}: {text}"));
            egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), is_chosen, name)
        });
        follow_focus(ui, &response);
        let mut look = *ui.style().interact(&response);
        if is_chosen {
            let open = ui.visuals().widgets.open;
            (look.weak_bg_fill, look.fg_stroke) = (open.weak_bg_fill, open.fg_stroke);
            look.bg_stroke = open.bg_stroke;
        }
        // The keyboard shows on the chosen one, too.
        if response.has_focus() {
            look.bg_stroke = egui::Stroke::new(2.0, egui::Color32::WHITE);
        }
        if is_chosen || response.hovered() || response.has_focus() {
            ui.painter().rect(
                part,
                look.corner_radius,
                look.weak_bg_fill,
                look.bg_stroke,
                inside,
            );
        }
        let font = TextStyle::Button.resolve(ui.style());
        let center = egui::Align2::CENTER_CENTER;
        ui.painter()
            .text(part.center(), center, text, font, look.text_color());
        if response.clicked() {
            clicked = Some(*value);
        }
    }
    clicked
}

/// All options below each other, or a menu when there are many.
pub fn choice_of<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    label: Label,
    has_name: bool,
    value: &mut T,
    options: &[Item<T>],
) -> bool {
    if options.len() > MOST_IN_VIEW {
        return menu(ui, id, label, has_name, value, options);
    }
    if has_name {
        name(ui, label);
    }
    let mut changed = false;
    for option in options {
        ui.scope(|ui| {
            // Name and description belong together.
            ui.spacing_mut().item_spacing.y = 0.0;
            let radio = ui.scope(|ui| {
                theme::mark_choice(ui, *value == option.value);
                ui.radio_value(value, option.value, option.name)
            });
            follow_focus(ui, &radio.inner);
            changed |= radio.inner.changed();
            let mut below_name = egui::Margin::ZERO;
            below_name.left = (ui.spacing().icon_width + ui.spacing().icon_spacing) as i8;
            egui::Frame::new().inner_margin(below_name).show(ui, |ui| {
                ui.label(RichText::new(&option.description).weak().small());
            });
        });
    }
    changed
}

/// A button that shows the chosen option and opens a menu with all of them.
pub fn menu<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    label: Label,
    has_name: bool,
    value: &mut T,
    options: &[Item<T>],
) -> bool {
    let mut changed = false;
    let chosen = options.iter().find(|option| option.value == *value);
    let is_beside = has_name && fits_one_line(ui);
    let above = (has_name && !is_beside).then(|| name(ui, label));
    ui.horizontal(|ui| {
        let name = above.or_else(|| is_beside.then(|| name_column(ui, label)));
        let button = ComboBox::from_id_salt(id)
            .selected_text(chosen.map_or("", |option| option.name))
            .width(ui.available_width())
            .height(MENU_HEIGHT.min(0.7 * ui.ctx().content_rect().height()))
            .truncate()
            .show_ui(ui, |ui| {
                for option in options {
                    let is_chosen = *value == option.value;
                    if menu_item(ui, is_chosen, option.name, &option.description).clicked() {
                        changed |= !is_chosen;
                        *value = option.value;
                    }
                }
            });
        let mut button = button.response.on_hover_text(label.help);
        if let Some(name) = name {
            button = button.labelled_by(name.id);
        }
        follow_focus(ui, &button);
    });
    if let Some(option) = options.iter().find(|option| option.value == *value) {
        ui.label(RichText::new(&option.description).weak().small());
    }
    changed
}

fn menu_item(ui: &mut egui::Ui, is_chosen: bool, name: &str, description: &str) -> egui::Response {
    let mut text = LayoutJob::default();
    // The colors come from the button, the weaker one from the theme.
    for (part, style, color) in [
        (name, TextStyle::Body, egui::Color32::PLACEHOLDER),
        ("\n", TextStyle::Small, egui::Color32::PLACEHOLDER),
        (
            description,
            TextStyle::Small,
            ui.visuals().weak_text_color(),
        ),
    ] {
        let format = egui::TextFormat::simple(style.resolve(ui.style()), color);
        text.append(part, 0.0, format);
    }
    let width = ui.available_width();
    let button = egui::Button::selectable(is_chosen, text)
        .wrap()
        .min_size(egui::vec2(width, 0.0));
    let item = ui.add(button);
    item.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), is_chosen, name)
    });
    follow_focus(ui, &item);
    item
}
