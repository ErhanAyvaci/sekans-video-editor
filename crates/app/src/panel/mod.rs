//! The list of settings on the left.

mod unit;
mod words;

use std::ops::RangeInclusive;

use eframe::egui::{
    self, DragValue, RichText, Slider, SliderClamping, TextEdit, TextStyle,
    collapsing_header::CollapsingState, scroll_area::ScrollBarVisibility,
};
use sekans_config::{
    BallMultiplierConfig, BladeMotion, COUNT_PLACEHOLDER, Field, ProjectConfig, fill_count, limits,
};

use crate::{
    settings::{Slot, ball, ball_mut, fit, random::Rng, session::Session, slot},
    theme,
};
use unit::Unit;
use words::Choice;

/// Column of the names to the left of sliders. A name that needs more gets a line of its own.
const NAME_WIDTH: f32 = 128.0;
/// Shorter sliders are too coarse; then the name moves above as well.
const SHORTEST_SLIDER: f32 = 80.0;
/// Width of the box with the number next to a slider.
const NUMBER_WIDTH: f32 = 96.0;
/// Width and height of the triangle in a title.
const TRIANGLE: f32 = 10.0;
/// Space between the frame of a title and what is in it. The frame reaches into the margin of the
/// list, so that the title still starts where the names below it start.
pub const TITLE_PADDING: f32 = 8.0;

struct Group {
    name: &'static str,
    /// Shown above the settings.
    intro: Option<&'static str>,
    /// In the order of the panel.
    fields: &'static [Field],
}

impl Group {
    /// Whether the title already says what the setting is called.
    fn names(&self, field: Field) -> bool {
        self.name == words::label(field)
    }
}

const GROUPS: [Group; 7] = [
    Group {
        name: "Toplar",
        intro: None,
        fields: &[
            Field::BallRadius,
            Field::MaxBalls,
            Field::Goal,
            Field::InitialBalls,
            Field::Gravity,
            Field::Bounce,
            Field::MaxSpeed,
        ],
    },
    Group {
        name: "Çoğalma kuralı",
        intro: Some("Top çembere çarpınca:"),
        fields: &[Field::SpawnRule, Field::MinImpactSpeed, Field::BallCooldown],
    },
    Group {
        name: "Kollar",
        intro: None,
        fields: &[
            Field::BladeMotion,
            Field::BladeCount,
            Field::BladeSpeed,
            Field::SqueezeDuration,
            Field::BladeLength,
            Field::BladeThickness,
        ],
    },
    Group {
        name: "Görünüm",
        intro: None,
        fields: &[Field::Look],
    },
    Group {
        name: "Yazılar",
        intro: Some("Başlıklarda {sayı} yazan yere hedef kendiliğinden gelir."),
        fields: &[Field::Title, Field::Subtitle, Field::CounterLabel],
    },
    Group {
        name: "Ses",
        intro: None,
        fields: &[Field::Timbre, Field::Volume],
    },
    Group {
        name: "Final ve süre",
        intro: Some("Final yazılarında {sayı} yazan yere ulaşılan top sayısı gelir."),
        fields: &[Field::TimeLimit, Field::GoalReached, Field::TimeUp],
    },
];

/// What the panel has to remember between frames.
pub struct Panel {
    /// The lucky number while it is being typed; it may be empty for a moment.
    seed_text: String,
}

impl Panel {
    pub fn new() -> Self {
        Self {
            seed_text: String::new(),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, rng: &mut Rng) {
        let mut editor = Editor {
            config: session.config().clone(),
            session,
            edited: None,
            picked: None,
        };
        let mode = format!("Mod: {}", Field::BallMultiplier.label());
        ui.heading(mode).on_hover_text(words::help(Field::Mode));
        ui.add_space(4.0);
        self.seed_row(ui, &mut editor, rng);
        ui.add_space(4.0);
        for (index, group) in GROUPS.iter().enumerate() {
            editor.group(ui, group, index == 0);
        }

        let Editor {
            config,
            edited,
            picked,
            ..
        } = editor;
        if let Some(result) = picked {
            session.replace(result);
        } else if let Some(field) = edited {
            session.edit(field, config);
        }
    }

    fn seed_row(&mut self, ui: &mut egui::Ui, editor: &mut Editor<'_>, rng: &mut Rng) {
        let id = egui::Id::unique("seed");
        if !ui.memory(|memory| memory.has_focus(id)) {
            self.seed_text = editor.config.seed.to_string();
        }
        ui.horizontal(|ui| {
            let label = name_column(ui, Field::Seed);
            let width = ui.available_width() - NUMBER_WIDTH - ui.spacing().item_spacing.x;
            let field = TextEdit::singleline(&mut self.seed_text)
                .id(id)
                .char_limit(20)
                .desired_width(f32::INFINITY);
            let response = ui
                .add_sized([width, theme::CONTROL_HEIGHT], field)
                .labelled_by(label.id)
                .on_hover_text(words::help(Field::Seed));
            if response.changed() {
                self.seed_text.retain(|c| c.is_ascii_digit());
                // Empty or too long: the last usable number stays and returns afterwards.
                if let Ok(seed) = self.seed_text.parse() {
                    editor.config.seed = seed;
                    editor.edited = Some(Field::Seed);
                }
            }
            let new = ui
                .add_sized(
                    [NUMBER_WIDTH, theme::CONTROL_HEIGHT],
                    egui::Button::new("Yeni numara"),
                )
                .on_hover_text("Rastgele yeni bir şans numarası seçer; başka ayar değişmez.");
            follow_focus(ui, &response);
            follow_focus(ui, &new);
            if new.clicked() {
                // Every number is a step of its own on the way back.
                let mut config = editor.config.clone();
                config.seed = rng.seed();
                editor.picked = Some(config);
            }
        });
    }
}

/// The title of a group, as wide as the list. Whether it was clicked.
fn title_row(
    ui: &mut egui::Ui,
    id: egui::Id,
    title: RichText,
    is_problem: bool,
    state: &CollapsingState,
    help: Option<Field>,
) -> bool {
    let size = egui::vec2(ui.available_width(), theme::CONTROL_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let frame = row.expand2(egui::vec2(TITLE_PADDING, 0.0));
    let mut response = ui.interact(frame, id.with("title"), egui::Sense::click());
    let name = title.text().to_owned();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, ui.is_enabled(), &name)
    });
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_expanded(state.is_open());
    });
    follow_focus(ui, &response);
    if let Some(field) = help {
        response = response.on_hover_text(words::help(field));
    }

    let visuals = theme::title_visuals(ui, &response);
    let color = visuals.text_color();
    ui.painter().rect(
        frame,
        visuals.corner_radius,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let icon = egui::Rect::from_center_size(row.left_center(), egui::Vec2::splat(TRIANGLE))
        .translate(egui::vec2(TRIANGLE / 2.0, 0.0));
    triangle(ui, icon, state.openness(ui.ctx()), color);
    let left = icon.right() + ui.spacing().item_spacing.x;
    let text = egui::WidgetText::from(title).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        row.right() - left,
        TextStyle::Body,
    );
    let top = row.center().y - text.size().y / 2.0;
    let color = if is_problem {
        theme::problem_color(&response)
    } else {
        color
    };
    ui.painter().galley(egui::pos2(left, top), text, color);
    response.clicked()
}

/// Points right when closed and down when open; stays inside `area` while it turns.
fn triangle(ui: &egui::Ui, area: egui::Rect, openness: f32, color: egui::Color32) {
    let turn = egui::emath::Rot2::from_angle((openness - 1.0) * std::f32::consts::FRAC_PI_2);
    let mut corners = [-150.0_f32, -30.0, 90.0].map(|angle| {
        area.center() + turn * egui::Vec2::angled(angle.to_radians()) * (area.width() / 2.0)
    });
    // In line with the names below at every angle.
    let gap = corners
        .iter()
        .map(|corner| corner.x)
        .fold(f32::MAX, f32::min)
        - area.left();
    corners.iter_mut().for_each(|corner| corner.x -= gap);
    ui.painter().add(egui::Shape::convex_polygon(
        corners.to_vec(),
        color,
        egui::Stroke::NONE,
    ));
}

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

/// Brings a widget that just got the keyboard into view, out of the faded edge.
fn follow_focus(ui: &egui::Ui, response: &egui::Response) {
    if response.gained_focus() {
        let area = response.rect.expand2(egui::vec2(0.0, theme::FADE));
        ui.scroll_to_rect(area, None);
    }
}

/// Name of the setting, with the explanation on hovering.
fn name(ui: &mut egui::Ui, field: Field) -> egui::Response {
    ui.label(words::label(field))
        .on_hover_text(words::help(field))
}

/// The name to the left of a control, as wide as all the others.
fn name_column(ui: &mut egui::Ui, field: Field) -> egui::Response {
    let label = name(ui, field);
    ui.add_space(NAME_WIDTH - label.rect.width());
    label
}

/// Whether name, slider and number fit into one line.
fn fits_one_line(ui: &egui::Ui, field: Field) -> bool {
    let font = TextStyle::Body.resolve(ui.style());
    let name =
        ui.painter()
            .layout_no_wrap(words::label(field).to_owned(), font, egui::Color32::WHITE);
    let gaps = 2.0 * ui.spacing().item_spacing.x;
    name.size().x <= NAME_WIDTH
        && NAME_WIDTH + SHORTEST_SLIDER + NUMBER_WIDTH + gaps <= ui.available_width()
}

/// Whether the current choices make use of the setting.
fn matters(field: Field, ball: &BallMultiplierConfig) -> bool {
    let spins = ball.blade_motion == BladeMotion::Spin;
    match field {
        Field::BladeCount => spins,
        Field::BladeSpeed => spins && ball.blade_count > 0,
        Field::SqueezeDuration => !spins,
        Field::BladeLength | Field::BladeThickness => !spins || ball.blade_count > 0,
        _ => true,
    }
}

fn count_range(field: Field, ball: &BallMultiplierConfig) -> RangeInclusive<u32> {
    // An unusable size is a problem of its own and must not close the other sliders.
    let radius = if limits::BALL_RADIUS.contains(&ball.ball_radius) {
        ball.ball_radius
    } else {
        *limits::BALL_RADIUS.start()
    };
    let most = fit::most_balls(radius);
    match field {
        Field::InitialBalls => limits::INITIAL_BALLS,
        Field::Goal => *limits::GOAL.start()..=most.min(*limits::GOAL.end()),
        Field::MaxBalls => *limits::MAX_BALLS.start()..=most,
        Field::BladeCount => limits::BLADE_COUNT,
        _ => unreachable!("{field:?} is not a count"),
    }
}

fn number_range(field: Field, ball: &BallMultiplierConfig) -> RangeInclusive<f32> {
    match field {
        Field::BallRadius => limits::BALL_RADIUS,
        Field::Gravity => limits::GRAVITY,
        Field::Bounce => limits::BOUNCE,
        Field::MaxSpeed => limits::MAX_SPEED,
        Field::MinImpactSpeed => limits::MIN_IMPACT_SPEED,
        Field::BallCooldown => limits::BALL_COOLDOWN,
        Field::BladeSpeed => limits::BLADE_SPEED,
        Field::BladeLength => {
            let longest = limits::longest_blade(ball.blade_motion, ball.ball_radius);
            let (start, end) = limits::BLADE_LENGTH.into_inner();
            start..=longest.clamp(start, end)
        }
        Field::BladeThickness => limits::BLADE_THICKNESS,
        Field::SqueezeDuration => limits::SQUEEZE_DURATION,
        Field::TimeLimit => limits::TIME_LIMIT,
        Field::Volume => limits::VOLUME,
        _ => unreachable!("{field:?} is not a number"),
    }
}

/// One pass over the panel.
struct Editor<'a> {
    session: &'a Session,
    /// Copy that the widgets change.
    config: ProjectConfig,
    edited: Option<Field>,
    /// Settings after a button, such as a one-click repair.
    picked: Option<ProjectConfig>,
}

impl Editor<'_> {
    fn has_error(&self, field: Field) -> bool {
        self.session
            .errors()
            .iter()
            .any(|error| error.field == field)
    }

    fn group(&mut self, ui: &mut egui::Ui, group: &Group, open: bool) {
        let problems = group
            .fields
            .iter()
            .filter(|field| self.has_error(**field))
            .count();
        let title = if problems == 0 {
            theme::section(group.name)
        } else {
            theme::section(format!("{} (düzeltilmeli)", group.name))
        };
        let help = group.fields.iter().find(|field| group.names(**field));
        let id = ui.make_persistent_id(group.name);
        let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, open);
        let clicked = title_row(ui, id, title, problems > 0, &state, help.copied());
        if clicked {
            state.toggle(ui);
        }
        state.show_body_unindented(ui, |ui| {
            if let Some(intro) = group.intro {
                ui.label(RichText::new(intro).weak().small());
            }
            for &field in group.fields {
                // A problem is never hidden.
                if matters(field, ball(self.session.config())) || self.has_error(field) {
                    self.row(ui, field, !group.names(field));
                }
            }
            // Keeps the next title away from what belongs to this one.
            ui.add_space(6.0);
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, field: Field, has_name: bool) {
        let limits = ball(&self.config).clone();
        let goal = limits.goal;
        let Some(slot) = slot(&mut self.config, field) else {
            return;
        };
        let top = ui.cursor().top();
        let is_slider = matches!(slot, Slot::Count(_) | Slot::Number(_));
        let is_choice = matches!(
            slot,
            Slot::SpawnRule(_) | Slot::BladeMotion(_) | Slot::Look(_) | Slot::Timbre(_)
        );
        if is_choice && has_name {
            name(ui, field);
        }
        let changed = match slot {
            Slot::Count(value) => {
                let range = count_range(field, &limits);
                let ends = f64::from(*range.start())..=f64::from(*range.end());
                number(ui, field, f64::from(*value), ends)
                    .inspect(|new| *value = new.round() as u32)
                    .is_some()
            }
            Slot::Number(value) => {
                let range = number_range(field, &limits);
                let ends = f64::from(*range.start())..=f64::from(*range.end());
                number(ui, field, f64::from(*value), ends)
                    .inspect(|new| {
                        // Rounding to f32 must not step over the end.
                        *value = (*new as f32).clamp(*range.start(), *range.end());
                    })
                    .is_some()
            }
            Slot::Text(value) => text(ui, field, value, goal),
            Slot::SpawnRule(value) => choice(ui, value),
            Slot::BladeMotion(value) => choice(ui, value),
            Slot::Look(value) => choice(ui, value),
            Slot::Timbre(value) => choice(ui, value),
            Slot::Seed(_) => false,
        };
        if changed {
            self.edited = Some(field);
        }

        if field == Field::BallRadius {
            capacity(ui, ball(self.session.config()));
        }
        for error in self.session.errors() {
            if error.field == field {
                ui.label(
                    RichText::new(&error.message)
                        .color(ui.visuals().error_fg_color)
                        .small(),
                );
            }
        }
        self.fixes(ui, field);
        // Lines of sliders stay close together; anything taller needs to be told apart.
        let one_line = theme::CONTROL_HEIGHT + 2.0 * ui.spacing().item_spacing.y;
        if !is_slider || ui.cursor().top() - top > one_line {
            ui.add_space(8.0);
        }
    }

    fn fixes(&mut self, ui: &mut egui::Ui, field: Field) {
        // Most of the time there is nothing to repair.
        if self.session.errors().is_empty() {
            return;
        }
        let mut fixes = fit::fixes(ball(self.session.config()));
        fixes.retain(|fix| fix.field == field);
        if fixes.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for fix in fixes {
                let button = ui
                    .button(&fix.label)
                    .on_hover_text("Sorunu tek tıkla düzeltir; “Geri al” ile dönülebilir.");
                follow_focus(ui, &button);
                if button.clicked() {
                    let mut config = self.session.config().clone();
                    *ball_mut(&mut config) = fix.result;
                    self.picked = Some(config);
                }
            }
        });
    }
}

fn capacity(ui: &mut egui::Ui, ball: &BallMultiplierConfig) {
    if !limits::BALL_RADIUS.contains(&ball.ball_radius) {
        return;
    }
    let most = fit::most_balls(ball.ball_radius);
    let text = RichText::new(format!("Bu boyutta en fazla {most} top sığar.")).small();
    ui.label(if fit::is_too_full(ball) {
        text.color(ui.visuals().warn_fg_color)
    } else {
        text.weak()
    });
}

/// A slider with a box to type in. Returns the new stored value when the user changed it.
fn number(ui: &mut egui::Ui, field: Field, stored: f64, range: RangeInclusive<f64>) -> Option<f64> {
    let unit = Unit::of(field);
    let old = unit.show(stored);
    let mut shown = old;
    let (start, end) = (unit.show(*range.start()), unit.show(*range.end()));
    // A value that no longer fits stays until the user changes it.
    let reach = start.min(old)..=end.max(old);

    let one_line = fits_one_line(ui, field);
    let label_above = (!one_line).then(|| name(ui, field));
    ui.horizontal(|ui| {
        let label = label_above.unwrap_or_else(|| name_column(ui, field));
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
                        .max_decimals(unit.decimals())
                        .trailing_fill(true),
                )
            })
            .inner;
        let speed = (reach.end() - reach.start()) / f64::from(rail);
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
            let part = part.labelled_by(label.id).on_hover_text(words::help(field));
            follow_focus(ui, &part);
        }
    });

    // Leaving the box unchanged must not round the value to what the box shows.
    if unit.format(shown) == unit.format(old) {
        return None;
    }
    Some(unit.store(shown).clamp(*range.start(), *range.end()))
}

fn choice<T: Choice>(ui: &mut egui::Ui, value: &mut T) -> bool {
    let mut changed = false;
    for &option in T::ALL {
        ui.scope(|ui| {
            // Name and description belong together.
            ui.spacing_mut().item_spacing.y = 0.0;
            let radio = ui.scope(|ui| {
                theme::mark_choice(ui, *value == option);
                ui.radio_value(value, option, option.name())
            });
            follow_focus(ui, &radio.inner);
            changed |= radio.inner.changed();
            let mut below_name = egui::Margin::ZERO;
            below_name.left = (ui.spacing().icon_width + ui.spacing().icon_spacing) as i8;
            egui::Frame::new().inner_margin(below_name).show(ui, |ui| {
                ui.label(RichText::new(option.describe()).weak().small());
            });
        });
    }
    changed
}

fn text(ui: &mut egui::Ui, field: Field, value: &mut String, goal: u32) -> bool {
    let most = limits::TEXT_MAX_CHARS;
    let length = value.chars().count();
    let label = ui
        .horizontal(|ui| {
            let label = name(ui, field);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let count = RichText::new(format!("{length}/{most} karakter")).small();
                ui.label(if length >= most {
                    count.color(ui.visuals().warn_fg_color)
                } else {
                    count.weak()
                });
            });
            label
        })
        .inner;
    let response = ui
        .add(
            TextEdit::singleline(value)
                .id_salt(field.path())
                .char_limit(most)
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id)
        .on_hover_text(match field {
            Field::CounterLabel => words::help(field).to_owned(),
            _ => format!(
                "{} {COUNT_PLACEHOLDER} yazarsan yerine sayı gelir.",
                words::help(field)
            ),
        });
    follow_focus(ui, &response);
    if let Some(sample) = sample(field, value, goal) {
        ui.label(RichText::new(sample).weak().small());
    }
    response.changed()
}

/// How the text will read in the video.
fn sample(field: Field, value: &str, goal: u32) -> Option<String> {
    // Any count below the goal will do where the real one is not known yet.
    let below_goal = goal * 3 / 4;
    if value.is_empty() {
        return Some("Boş bırakıldı, videoda görünmez.".to_owned());
    }
    match field {
        Field::CounterLabel => Some(format!("Videoda örneğin: {value}: {below_goal}")),
        _ if !value.contains(COUNT_PLACEHOLDER) => None,
        Field::TimeUp => Some(format!(
            "Videoda örneğin: {}",
            fill_count(value, below_goal)
        )),
        _ => Some(format!("Videoda: {}", fill_count(value, goal))),
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Color32, Event, Key, Rect, Role, Shape, epaint::ClippedShape};

    use super::*;
    use crate::screen::Screen;
    use crate::theme::tests::{READABLE, VISIBLE, contrast};

    struct Editing {
        session: Session,
        panel: Panel,
        rng: Rng,
    }

    fn editing(change: impl FnOnce(&mut ProjectConfig)) -> Editing {
        let mut config = ProjectConfig::default();
        change(&mut config);
        Editing {
            session: Session::new(config),
            panel: Panel::new(),
            rng: Rng::new(1),
        }
    }

    fn draw(state: &mut Editing, ui: &mut egui::Ui) {
        state.panel.show(ui, &mut state.session, &mut state.rng);
    }

    fn screen(change: impl FnOnce(&mut ProjectConfig)) -> Screen<Editing> {
        Screen::new(editing(change), draw)
    }

    fn open_all(screen: &mut Screen<Editing>) {
        for group in &GROUPS[1..] {
            screen.click(group.name);
        }
    }

    #[test]
    fn every_setting_has_its_place() {
        let above_the_groups = [Field::Mode, Field::Seed];
        // Containers and what the application fills in itself. Everything else belongs in the
        // panel; whoever adds a setting to the config has to decide here.
        let automatic = [
            Field::SchemaVersion,
            Field::AppVersion,
            Field::BallMultiplier,
            Field::Texts,
            Field::Sound,
        ];
        for field in Field::ALL {
            let places = GROUPS
                .iter()
                .flat_map(|group| group.fields)
                .chain(&above_the_groups)
                .chain(&automatic)
                .filter(|other| **other == field)
                .count();
            assert_eq!(places, 1, "{field:?}");
            let has_value = slot(&mut ProjectConfig::default(), field).is_some();
            let is_shown = !automatic.contains(&field);
            assert_eq!(has_value, is_shown && field != Field::Mode, "{field:?}");
            assert_eq!(words::help(field).ends_with('.'), is_shown, "{field:?}");
        }
    }

    #[test]
    fn all_settings_of_the_chosen_motion_are_on_the_screen() {
        for motion in BladeMotion::ALL {
            let mut screen = screen(|config| ball_mut(config).blade_motion = motion);
            open_all(&mut screen);
            assert!(screen.shows("Mod: Top Katlama"));
            assert!(screen.shows("Şans numarası"));
            for field in GROUPS.iter().flat_map(|group| group.fields) {
                let expected = match field {
                    Field::BladeCount | Field::BladeSpeed => motion == BladeMotion::Spin,
                    Field::SqueezeDuration => motion != BladeMotion::Spin,
                    _ => true,
                };
                assert_eq!(screen.shows(words::label(*field)), expected, "{field:?}");
            }
            for option in ["Toplam x2", "Makas", "Normal", "Cam/Çan"] {
                assert!(screen.shows(option), "{option}");
            }
        }
    }

    /// The names of all settings with a slider, and all sliders, from top to bottom.
    fn names_and_sliders(screen: &Screen<Editing>) -> Vec<(Rect, Rect)> {
        let mut config = ProjectConfig::default();
        let mut fields: Vec<_> = GROUPS.iter().flat_map(|group| group.fields).collect();
        fields.retain(|field| {
            let slot = slot(&mut config, **field);
            let has_slider = matches!(slot, Some(Slot::Count(_) | Slot::Number(_)));
            has_slider && screen.shows(words::label(**field))
        });
        let names = fields
            .iter()
            .map(|field| screen.bounds(words::label(**field)));
        let sliders = screen.all_bounds(Role::Slider);
        assert_eq!(names.len(), sliders.len());
        names.zip(sliders).collect()
    }

    #[test]
    fn names_stand_beside_their_sliders() {
        for motion in [BladeMotion::Spin, BladeMotion::Press] {
            let mut screen = screen(|config| ball_mut(config).blade_motion = motion);
            open_all(&mut screen);
            let rows = names_and_sliders(&screen);
            for (name, slider) in &rows {
                assert!((name.center().y - slider.center().y).abs() < 1.0);
                assert!(name.right() < slider.left(), "{name:?} {slider:?}");
                assert_eq!(slider.x_range(), rows[0].1.x_range());
                assert_eq!(name.left(), rows[0].0.left());
            }
        }
    }

    #[test]
    fn names_move_above_when_there_is_no_room() {
        let mut screen = Screen::with_width(310.0, editing(|_| {}), draw);
        open_all(&mut screen);
        for (name, slider) in names_and_sliders(&screen) {
            assert!(name.bottom() <= slider.top(), "{name:?} {slider:?}");
            assert!(slider.width() >= SHORTEST_SLIDER);
        }
        let numbers = screen.all_bounds(Role::SpinButton);
        assert!(
            numbers.iter().all(|number| number.right() <= 310.0),
            "{numbers:?}"
        );
    }

    #[test]
    fn the_whole_line_of_a_title_opens_and_closes_its_settings() {
        let mut screen = screen(|_| {});
        let title = screen.bounds("Toplar");
        assert!(title.width() > 350.0, "{title:?}");
        let far_right = title.right_center() - egui::vec2(5.0, 0.0);
        for is_open in [false, true] {
            screen.click_at(far_right);
            screen.frame(vec![]);
            assert_eq!(screen.shows("Hedef"), is_open);
        }
    }

    /// The frame that is painted around a title, with the triangle and the text in it.
    fn painted_title(screen: &Screen<Editing>, title: Rect) -> (Rect, Rect, Rect) {
        let (mut frame, mut triangle, mut text) = (None, None, None);
        for ClippedShape {
            clip_rect, shape, ..
        } in screen.shapes()
        {
            let area = shape.visual_bounding_rect();
            if !title.expand(1.0).contains_rect(area) {
                continue;
            }
            assert!(clip_rect.contains_rect(area), "{area:?} is cut");
            match shape {
                Shape::Rect(rect) if rect.fill != Color32::TRANSPARENT => frame = Some(area),
                Shape::Path(path) if path.points.len() == 3 => {
                    triangle = Some(Rect::from_points(&path.points));
                }
                Shape::Text(shape) => text = Some(shape.galley.rect.translate(shape.pos.to_vec2())),
                _ => {}
            }
        }
        (frame.unwrap(), triangle.unwrap(), text.unwrap())
    }

    fn button(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn titles_stay_inside_their_frame() {
        // As wide as in the window, with the same margin around it.
        let mut screen = Screen::with_width(
            400.0,
            // One of the titles also says that something is wrong.
            editing(|config| ball_mut(config).ball_radius = 18.0),
            |state, ui| {
                egui::Frame::new()
                    .inner_margin(theme::GAP)
                    .show(ui, |ui| draw(state, ui));
            },
        );
        let mut checked = 0;
        for is_pressed in [false, true] {
            for _ in ["as it starts", "the other way round"] {
                for group in &GROUPS {
                    let mut name = format!("{} (düzeltilmeli)", group.name);
                    if !screen.shows(&name) {
                        name = group.name.to_owned();
                    }
                    let title = screen.bounds(&name);
                    screen.frame(vec![Event::PointerMoved(title.center())]);
                    if is_pressed {
                        // Looks the same as with the keyboard on it.
                        screen.frame(vec![button(title.center(), true)]);
                    }
                    screen.frame(vec![]);
                    let (frame, triangle, text) = painted_title(&screen, title);
                    let inside = frame.shrink2(egui::vec2(TITLE_PADDING, 4.0)).expand(0.01);
                    assert!(inside.contains_rect(triangle), "{name}: {triangle:?}");
                    assert!(inside.contains_rect(text), "{name}: {text:?}");
                    assert!(triangle.right() + 4.0 < text.left(), "{name}");
                    for part in [triangle, text] {
                        let off = part.center().y - frame.center().y;
                        assert!(off.abs() <= 1.5, "{name}: {off}");
                    }
                    let names = f32::from(theme::GAP);
                    assert!((inside.left() - names).abs() < 0.1, "{name}");
                    checked += 1;
                    if !is_pressed {
                        screen.frame(vec![button(title.center(), true)]);
                    }
                    screen.frame(vec![button(title.center(), false)]);
                    screen.frame(vec![Event::PointerGone]);
                }
            }
        }
        assert_eq!(checked, 4 * GROUPS.len());
    }

    /// The list as in the smallest window, with all groups open.
    fn small_list() -> Screen<Editing> {
        let mut screen = Screen::with_width(384.0, editing(|_| {}), |state, ui| {
            scrolling(ui, |ui| draw(state, ui));
        });
        open_all(&mut screen);
        screen.set_height(320.0);
        screen
    }

    /// Whether the widget is in view and not in the faded edge.
    fn is_clear(area: Rect) -> bool {
        area.top() >= 0.0 && area.bottom() <= 320.0 - 0.9 * theme::FADE
    }

    fn last_setting(screen: &Screen<Editing>) -> Rect {
        let name = screen.bounds(words::label(Field::TimeUp));
        let field = screen.all_bounds(Role::TextInput).pop().unwrap();
        assert!(name.bottom() < field.top());
        field
    }

    fn wheel(lines: f32) -> Event {
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, lines),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_wheel_scrolls_to_the_end_and_changes_nothing() {
        // Over a slider and over a number.
        for role in [Role::Slider, Role::SpinButton] {
            let mut screen = small_list();
            assert!(last_setting(&screen).top() > 1000.0);
            let before = screen.state.session.config().clone();
            let start = screen.all_bounds(role)[0];
            screen.frame(vec![Event::PointerMoved(start.center())]);
            screen.frame(vec![wheel(-1.0)]);
            screen.frame(vec![]);
            assert!(screen.all_bounds(role)[0].top() < start.top());
            for _ in 0..80 {
                screen.frame(vec![wheel(-3.0)]);
            }
            assert!(is_clear(last_setting(&screen)));
            assert_eq!(screen.state.session.config(), &before);
            assert_eq!(screen.state.session.revision(), 0);
        }
    }

    #[test]
    fn the_list_follows_the_keyboard() {
        let mut screen = small_list();
        let mut seen = 0;
        let mut was_last = false;
        for _ in 0..70 {
            screen.press(Key::Tab);
            screen.frame(vec![]);
            screen.frame(vec![]);
            let Some(focused) = screen.focused() else {
                continue;
            };
            assert!(
                focused.top() >= -0.1 && focused.bottom() <= 320.1,
                "{focused:?}"
            );
            seen += 1;
            was_last |= last_setting(&screen) == focused && is_clear(focused);
        }
        assert!(seen > 40 && was_last, "{seen}");
    }

    #[test]
    fn a_list_without_a_bar_shows_that_it_goes_on() {
        // Colored corners from the ground to nothing.
        let fades = |screen: &Screen<Editing>| {
            let shapes = screen.shapes().iter();
            let mut fades: Vec<_> = shapes
                .filter(|shape| matches!(shape.shape, Shape::Mesh(_)))
                .map(|shape| shape.shape.visual_bounding_rect().center().y > 160.0)
                .collect();
            fades.sort_unstable();
            fades
        };
        let mut screen = small_list();
        assert_eq!(fades(&screen), [true], "only below");
        screen.frame(vec![Event::PointerMoved(egui::pos2(100.0, 100.0))]);
        screen.frame(vec![wheel(-6.0)]);
        screen.frame(vec![]);
        assert_eq!(fades(&screen), [false, true]);
        for _ in 0..80 {
            screen.frame(vec![wheel(-3.0)]);
        }
        assert_eq!(fades(&screen), [false], "nothing more below");
    }

    #[test]
    fn the_longest_numbers_fit_into_their_boxes() {
        for at_end in [false, true] {
            for motion in [BladeMotion::Spin, BladeMotion::Press] {
                let mut screen = screen(|config| {
                    ball_mut(config).blade_motion = motion;
                    let limits = ball(config).clone();
                    for field in GROUPS.iter().flat_map(|group| group.fields) {
                        if let Some(Slot::Number(value)) = slot(config, *field) {
                            let range = number_range(*field, &limits);
                            // Not round, so that all decimals are shown.
                            *value = if at_end {
                                *range.end() * 0.9987
                            } else {
                                *range.start() + (range.end() - range.start()) * 0.0123
                            };
                        }
                    }
                });
                for group in &GROUPS {
                    if !screen.shows(words::label(group.fields[0])) || group.names(group.fields[0])
                    {
                        let problem = format!("{} (düzeltilmeli)", group.name);
                        let name = if screen.shows(&problem) {
                            &problem
                        } else {
                            group.name
                        };
                        screen.click(name);
                    }
                }
                let numbers = screen.all_bounds(Role::SpinButton);
                assert!(numbers.len() > 8, "{numbers:?}");
                for number in numbers {
                    assert_eq!(number.width(), NUMBER_WIDTH);
                    assert!(number.right() <= 360.0);
                }
            }
        }
    }

    #[test]
    fn choosing_another_motion_swaps_the_settings() {
        let mut screen = screen(|_| {});
        open_all(&mut screen);
        assert!(screen.shows("Kol sayısı") && !screen.shows("Sıkıştırma süresi"));
        screen.click("Makas");
        assert_eq!(
            ball(screen.state.session.config()).blade_motion,
            BladeMotion::Scissors
        );
        screen.frame(vec![]);
        assert!(!screen.shows("Kol sayısı") && screen.shows("Sıkıştırma süresi"));
    }

    #[test]
    fn a_problem_is_shown_and_solved_with_one_click() {
        let mut screen = screen(|config| ball_mut(config).ball_radius = 18.0);
        assert!(screen.shows("Bu boyutta en fazla 271 top sığar."));
        assert!(screen.shows("Toplar (düzeltilmeli)"));
        let message = screen.state.session.errors()[0].message.clone();
        assert!(screen.shows(&message));
        // Looking at it changes nothing.
        assert_eq!(ball(screen.state.session.config()).goal, 1000);
        assert_eq!(screen.state.session.revision(), 0);

        screen.click("Top sayısını 271 yap");
        assert_eq!(ball(screen.state.session.config()).goal, 271);
        assert_eq!(screen.state.session.errors(), []);
        screen.frame(vec![]);
        assert!(screen.shows("Toplar") && !screen.shows(&message));
    }

    #[test]
    fn numbers_can_be_typed() {
        let mut screen = screen(|_| {});
        screen.click("9 px");
        screen.frame(vec![Event::Text("7,5".to_owned())]);
        assert_eq!(ball(screen.state.session.config()).ball_radius, 9.0);
        screen.press(Key::Enter);
        assert_eq!(ball(screen.state.session.config()).ball_radius, 7.5);
        // More than fits ends at the last ball that does.
        screen.click("%90");
        screen.frame(vec![Event::Text("250".to_owned())]);
        screen.press(Key::Enter);
        assert_eq!(ball(screen.state.session.config()).bounce, 1.0);
    }

    #[test]
    fn walking_through_with_the_keyboard_changes_nothing() {
        let mut screen = screen(|config| {
            // Values that the boxes show rounded, and one that is too large.
            ball_mut(config).blade_speed = 0.8;
            ball_mut(config).ball_radius = 18.03;
        });
        open_all(&mut screen);
        let before = screen.state.session.config().clone();
        for _ in 0..80 {
            screen.press(Key::Tab);
        }
        assert_eq!(screen.state.session.config(), &before);
        assert_eq!(screen.state.session.revision(), 0);
    }

    #[test]
    fn sliders_follow_the_arrow_keys() {
        let mut screen = screen(|_| {});
        let before = ball(screen.state.session.config()).clone();
        // Lucky number, its button, the header of the group, then the first slider.
        for _ in 0..4 {
            screen.press(Key::Tab);
        }
        screen.press(Key::ArrowRight);
        let after = ball(screen.state.session.config());
        assert!(after.ball_radius > before.ball_radius);
        assert_eq!(after.goal, before.goal);
    }

    #[test]
    fn slider_ends_stop_at_what_fits() {
        let mut ball = BallMultiplierConfig {
            ball_radius: 18.0,
            ..Default::default()
        };
        assert_eq!(count_range(Field::Goal, &ball), 10..=271);
        assert_eq!(count_range(Field::MaxBalls, &ball), 10..=271);
        ball.ball_radius = 4.0;
        assert_eq!(count_range(Field::MaxBalls, &ball), limits::MAX_BALLS);
        ball.ball_radius = 40.0;
        assert_eq!(number_range(Field::BladeLength, &ball), 60.0..=304.0);
        ball.blade_motion = BladeMotion::Press;
        assert_eq!(
            number_range(Field::BladeLength, &ball),
            limits::BLADE_LENGTH
        );
    }

    #[test]
    fn texts_are_shown_as_in_the_video() {
        let title = "{sayı} topa ulaşabilir mi?";
        let sample = |field, text| sample(field, text, 1000);
        assert_eq!(
            sample(Field::Title, title).unwrap(),
            "Videoda: 1000 topa ulaşabilir mi?"
        );
        assert_eq!(
            sample(Field::CounterLabel, "Toplar").unwrap(),
            "Videoda örneğin: Toplar: 750"
        );
        assert_eq!(sample(Field::Subtitle, "Düz yazı"), None);
        assert!(sample(Field::Subtitle, "").unwrap().starts_with("Boş"));
    }

    #[test]
    fn a_circle_that_is_not_chosen_is_visible() {
        let mut screen = screen(|_| {});
        open_all(&mut screen);
        screen.frame(vec![]);
        for is_hovered in [false, true] {
            let place = screen.bounds("Makas");
            if is_hovered {
                screen.frame(vec![Event::PointerMoved(place.center())]);
                screen.frame(vec![]);
            }
            let shapes = screen.shapes().iter().map(|shape| &shape.shape);
            let circles: Vec<_> = shapes
                .filter_map(|shape| match shape {
                    Shape::Circle(circle) if place.contains(circle.center) => Some(circle),
                    _ => None,
                })
                .collect();
            assert_eq!(circles.len(), 1);
            for behind in [theme::GROUND, circles[0].fill] {
                let contrast = contrast(circles[0].stroke.color, behind);
                assert!(
                    contrast >= VISIBLE,
                    "{is_hovered} {behind:?}: {contrast:.2}"
                );
            }
        }
    }

    #[test]
    fn a_title_with_a_problem_is_readable_in_every_state() {
        let mut screen = screen(|config| ball_mut(config).ball_radius = 18.0);
        let title = screen.bounds("Toplar (düzeltilmeli)");
        let center = title.center();
        let states = [
            vec![],
            vec![Event::PointerMoved(center)],
            vec![button(center, true)],
        ];
        let mut fills = Vec::new();
        for events in states {
            screen.frame(events);
            screen.frame(vec![]);
            let (mut fill, mut text) = (theme::GROUND, None);
            for ClippedShape { shape, .. } in screen.shapes() {
                if !title
                    .expand(1.0)
                    .contains_rect(shape.visual_bounding_rect())
                {
                    continue;
                }
                match shape {
                    Shape::Rect(rect) if rect.fill != Color32::TRANSPARENT => fill = rect.fill,
                    Shape::Text(shape) => text = Some(shape.fallback_color),
                    _ => {}
                }
            }
            let contrast = contrast(text.unwrap(), fill);
            assert!(contrast >= READABLE, "{fill:?}: {contrast:.2}");
            fills.push(fill);
        }
        fills.dedup();
        assert_eq!(fills.len(), 3, "all three look different");
    }

    #[test]
    fn every_new_lucky_number_is_a_step_of_its_own() {
        let mut screen = screen(|_| {});
        let seed = |screen: &Screen<Editing>| screen.state.session.config().seed;
        let mut seeds = vec![seed(&screen)];
        for _ in 0..3 {
            screen.click("Yeni numara");
            seeds.push(seed(&screen));
        }
        // Typing a number is one step, however many digits it has.
        let field = screen.center_of_text_field();
        screen.click_at(field);
        for digit in ["1", "2", "3"] {
            screen.frame(vec![Event::Text(digit.to_owned())]);
        }
        assert!(seed(&screen).to_string().contains("123"));
        while let Some(expected) = seeds.pop() {
            screen.state.session.undo();
            assert_eq!(seed(&screen), expected);
        }
        assert!(!screen.state.session.can_undo());
    }

    #[test]
    fn a_new_lucky_number_changes_nothing_else() {
        let mut screen = screen(|_| {});
        screen.click("Yeni numara");
        let mut config = screen.state.session.config().clone();
        assert_ne!(config.seed, 1);
        config.seed = 1;
        assert_eq!(config, ProjectConfig::default());
    }
}
