//! The list of settings on the left.

pub mod unit;
mod words;

use std::ops::RangeInclusive;

use eframe::egui::{
    self, ComboBox, DragValue, RichText, Slider, SliderClamping, TextEdit, TextStyle,
    collapsing_header::CollapsingState, scroll_area::ScrollBarVisibility, text::LayoutJob,
};
use sekans_config::{
    BallMultiplierConfig, COUNT_PLACEHOLDER, Field, ProjectConfig, fill_count, limits,
    styles::{self, Kind, Style},
};

use crate::{
    settings::{Slot, ball, ball_mut, fit, random::Rng, session::Session, slot},
    theme,
};
use unit::Unit;
use words::Choice;

/// Column of the names to the left of sliders and menus.
const NAME_WIDTH: f32 = 128.0;
/// Shorter sliders are too coarse; then the names move above.
const SHORTEST_SLIDER: f32 = 80.0;
/// Width of the box with the number next to a slider.
const NUMBER_WIDTH: f32 = 96.0;
/// Extra space around whatever is taller than a line with a slider.
const ROW_GAP: f32 = 8.0;
/// More options than this open as a menu, so that the list of settings stays short.
const MOST_IN_VIEW: usize = 4;
/// Height of such a menu before it scrolls.
const MENU_HEIGHT: f32 = 380.0;
/// Width and height of the triangle in a title.
const TRIANGLE: f32 = 10.0;
/// Space between the frame of a title and what is in it. The frame reaches into the margin of the
/// list, so that the title still starts where the names below it start.
pub const TITLE_PADDING: f32 = 8.0;

struct Group {
    name: &'static str,
    /// A hint and the setting above which it is shown.
    intro: Option<(Field, &'static str)>,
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
        intro: Some((Field::SpawnRule, "Top çembere çarpınca:")),
        fields: &[Field::SpawnRule, Field::MinImpactSpeed, Field::BallCooldown],
    },
    Group {
        name: "Kollar",
        intro: None,
        fields: &[
            // Followed by the settings of the chosen style.
            Field::ArmStyle,
            Field::SqueezeEffect,
        ],
    },
    Group {
        name: "Görünüm",
        intro: None,
        fields: &[Field::Look],
    },
    Group {
        name: "Yazılar",
        intro: Some((
            Field::Title,
            "Başlıklarda {sayı} yazan yere hedef kendiliğinden gelir.",
        )),
        fields: &[Field::Title, Field::Subtitle, Field::CounterLabel],
    },
    Group {
        name: "Ses",
        intro: None,
        fields: &[
            Field::Timbre,
            Field::Volume,
            Field::HitVolume,
            Field::MilestoneVolume,
            Field::FinaleVolume,
        ],
    },
    Group {
        name: "Final ve süre",
        intro: Some((
            Field::GoalReached,
            "Final yazılarında {sayı} yazan yere ulaşılan top sayısı gelir.",
        )),
        fields: &[
            Field::BurstCondition,
            Field::TimeLimit,
            Field::GoalReached,
            Field::TimeUp,
        ],
    },
];

impl Group {
    fn fields(&self, ball: &BallMultiplierConfig) -> Vec<Field> {
        let mut fields = self.fields.to_vec();
        if let Some(place) = fields.iter().position(|f| *f == Field::ArmStyle) {
            let settings = ball.arms.style().settings.iter().map(Field::ArmSetting);
            fields.splice(place + 1..place + 1, settings);
        }
        fields
    }
}

/// What the panel has to remember between frames.
pub struct Panel {
    /// The lucky number while it is being typed; it may be empty for a moment.
    seed_text: String,
    /// The styles of the arms on offer.
    styles: &'static [&'static Style],
}

impl Panel {
    pub fn new() -> Self {
        Self::with_styles(styles::ALL)
    }

    fn with_styles(styles: &'static [&'static Style]) -> Self {
        Self {
            seed_text: String::new(),
            styles,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, rng: &mut Rng) {
        let mut editor = Editor {
            config: session.config().clone(),
            session,
            styles: self.styles,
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

/// The name to the left of a control, as wide as all the others. A long one takes two lines.
fn name_column(ui: &mut egui::Ui, field: Field) -> egui::Response {
    let font = TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let text = words::label(field).to_owned();
    let text = ui.painter().layout(text, font, color, NAME_WIDTH);
    let label = if text.rows.len() > 1 {
        ui.label(text).on_hover_text(words::help(field))
    } else {
        name(ui, field)
    };
    ui.add_space(NAME_WIDTH - label.rect.width());
    label
}

/// Whether name, slider and number fit into one line.
fn fits_one_line(ui: &egui::Ui) -> bool {
    let gaps = 2.0 * ui.spacing().item_spacing.x;
    NAME_WIDTH + SHORTEST_SLIDER + NUMBER_WIDTH + gaps <= ui.available_width()
}

/// Whether the current choices make use of the setting.
fn matters(field: Field, ball: &BallMultiplierConfig) -> bool {
    match field {
        Field::SqueezeEffect => ball.arms.style().squeezes,
        Field::ArmSetting(setting) => ball.arms.uses(setting, ball.ball_radius),
        _ => true,
    }
}

fn count_range(field: Field, ball: &BallMultiplierConfig) -> RangeInclusive<u32> {
    let most = fit::most_balls(ball);
    match field {
        Field::InitialBalls => limits::INITIAL_BALLS,
        Field::Goal => *limits::GOAL.start()..=most.min(*limits::GOAL.end()),
        Field::MaxBalls => *limits::MAX_BALLS.start()..=most,
        Field::ArmSetting(setting) => match &setting.kind {
            Kind::Count(range) => range.clone(),
            _ => unreachable!("{field:?} is not a count"),
        },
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
        Field::ArmSetting(setting) => ball
            .arms
            .number_range(setting, ball.ball_radius)
            .expect("only for numbers"),
        Field::TimeLimit => limits::TIME_LIMIT,
        Field::Volume | Field::HitVolume | Field::MilestoneVolume | Field::FinaleVolume => {
            limits::VOLUME
        }
        _ => unreachable!("{field:?} is not a number"),
    }
}

/// One pass over the panel.
struct Editor<'a> {
    session: &'a Session,
    styles: &'static [&'static Style],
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
        let fields = group.fields(ball(self.session.config()));
        let problems = fields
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
            let mut is_tight = false;
            for field in fields {
                // A problem is never hidden.
                if matters(field, ball(self.session.config())) || self.has_error(field) {
                    let is_slider = matches!(
                        slot(&mut self.config, field),
                        Some(Slot::Count(_) | Slot::Number(_))
                    );
                    if is_tight && !is_slider {
                        ui.add_space(ROW_GAP);
                    }
                    if let Some((first, intro)) = group.intro
                        && first == field
                    {
                        ui.label(RichText::new(intro).weak().small());
                    }
                    is_tight = self.row(ui, field, !group.names(field));
                }
            }
            // Keeps the next title away from what belongs to this one.
            ui.add_space(6.0);
        });
    }

    /// Whether the next slider may follow closely.
    fn row(&mut self, ui: &mut egui::Ui, field: Field, has_name: bool) -> bool {
        let limits = ball(&self.config).clone();
        let goal = limits.goal;
        let Some(slot) = slot(&mut self.config, field) else {
            return false;
        };
        let top = ui.cursor().top();
        let is_slider = matches!(slot, Slot::Count(_) | Slot::Number(_));
        let is_choice = !is_slider && !matches!(slot, Slot::Text(_) | Slot::Seed(_));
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
            Slot::ArmStyle(arms) => {
                let mut style = arms.style();
                let options = self
                    .styles
                    .iter()
                    .map(|s| Item::new(*s, s.name, s.description));
                // This list grows, so it is a menu from the start.
                let changed = menu(
                    ui,
                    field,
                    has_name,
                    &mut style,
                    &options.collect::<Vec<_>>(),
                );
                if changed {
                    arms.change_style(style, limits.ball_radius);
                }
                changed
            }
            Slot::Option(value, choices) => {
                let options = choices
                    .iter()
                    .map(|c| Item::new(c.id, c.name, c.description));
                choice_of(ui, field, has_name, value, &options.collect::<Vec<_>>())
            }
            Slot::SpawnRule(value) => choice(ui, field, has_name, value),
            Slot::SqueezeEffect(value) => choice(ui, field, has_name, value),
            Slot::BurstCondition(value) => choice(ui, field, has_name, value),
            Slot::Look(value) => choice(ui, field, has_name, value),
            Slot::Timbre(value) => choice(ui, field, has_name, value),
            Slot::Seed(_) => false,
        };
        if changed {
            let ball = ball_mut(&mut self.config);
            match field {
                Field::BallRadius => fit::resize(ball, ball.ball_radius),
                Field::ArmSetting(setting) => ball.arms.renew(setting.id, ball.ball_radius),
                Field::ArmStyle => ball.follow_style(limits.arms.style()),
                _ => {}
            }
            if is_choice {
                // Every click is a step of its own on the way back.
                self.picked = Some(self.config.clone());
            } else {
                self.edited = Some(field);
            }
        }

        let is_valid = self.session.errors().is_empty();
        if let Some(note) = note(field, ball(self.session.config()), is_valid) {
            let text = RichText::new(note.text).small();
            ui.label(if note.is_warning {
                text.color(ui.visuals().warn_fg_color)
            } else {
                text.weak()
            });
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
        let is_tight = is_slider && ui.cursor().top() - top <= one_line;
        if !is_tight {
            ui.add_space(ROW_GAP);
        }
        is_tight
    }

    fn fixes(&mut self, ui: &mut egui::Ui, field: Field) {
        let now = ball(self.session.config());
        // Most of the time there is nothing to repair.
        let mut fixes = if !self.session.errors().is_empty() {
            fit::fixes(now)
        } else if field == Field::BurstCondition {
            fit::ways_to_burst(now)
        } else {
            return;
        };
        fixes.retain(|fix| fix.field == field);
        if fixes.is_empty() {
            return;
        }
        let max_balls = now.max_balls;
        ui.horizontal_wrapped(|ui| {
            for fix in fixes {
                let mut help = "Tek tıkla ayarlar; “Geri al” ile dönülebilir.".to_owned();
                if fix.result.max_balls != max_balls {
                    help += &format!(" “En fazla top” {} olur.", fix.result.max_balls);
                }
                let button = ui.button(&fix.label).on_hover_text(help);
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

/// What the current settings mean, below one of them.
struct Note {
    text: String,
    is_warning: bool,
}

/// Problems come first: what the finale will be like is only told for settings without any.
fn note(field: Field, ball: &BallMultiplierConfig, is_valid: bool) -> Option<Note> {
    let is_calm = is_valid && !ball.bursts_at_goal();
    match field {
        // The finale is in another group, which may be closed.
        Field::Goal if is_calm => Some(Note {
            text: format!(
                "Çember {} topla dolar; bu hedefle sonda patlama olmaz.",
                ball.full_from()
            ),
            is_warning: false,
        }),
        Field::BurstCondition if is_calm => Some(Note {
            text: format!(
                "Bu ayarlarla sonda patlama olmaz. Çemberin dolması için hedefi en az {} yap{}.",
                ball.full_from(),
                // Very few balls do not fill the circle at any size.
                if fit::ways_to_burst(ball).len() > 1 {
                    " veya topu büyüt"
                } else {
                    ""
                }
            ),
            is_warning: true,
        }),
        Field::BallRadius if limits::BALL_RADIUS.contains(&ball.ball_radius) => Some(Note {
            text: format!("Bu boyutta en fazla {} top sığar.", fit::most_balls(ball)),
            is_warning: fit::is_too_full(ball),
        }),
        _ => None,
    }
}

/// Whether small values need as much of the slider as large ones: from 10 to 100 it is as far as
/// from 1000 to 10,000.
fn is_logarithmic(field: Field) -> bool {
    matches!(field, Field::Goal | Field::MaxBalls)
}

/// A slider with a box to type in. Returns the new stored value when the user changed it.
fn number(ui: &mut egui::Ui, field: Field, stored: f64, range: RangeInclusive<f64>) -> Option<f64> {
    let unit = Unit::of(field);
    let old = unit.show(stored);
    let mut shown = old;
    let (start, end) = (unit.show(*range.start()), unit.show(*range.end()));
    // A value that no longer fits stays until the user changes it.
    let reach = start.min(old)..=end.max(old);

    let one_line = fits_one_line(ui);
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
                        .logarithmic(is_logarithmic(field))
                        .max_decimals(unit.decimals())
                        .trailing_fill(true),
                )
            })
            .inner;
        let speed = if is_logarithmic(field) {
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

/// An option with its name and a sentence about it.
struct Item<T> {
    value: T,
    name: &'static str,
    description: String,
}

impl<T> Item<T> {
    fn new(value: T, name: &'static str, description: impl Into<String>) -> Self {
        Self {
            value,
            name,
            description: description.into(),
        }
    }
}

fn choice<T: Choice>(ui: &mut egui::Ui, field: Field, has_name: bool, value: &mut T) -> bool {
    let options = T::ALL.iter().map(|o| Item::new(*o, o.name(), o.describe()));
    choice_of(ui, field, has_name, value, &options.collect::<Vec<_>>())
}

/// All options below each other, or a menu when there are many.
fn choice_of<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    field: Field,
    has_name: bool,
    value: &mut T,
    options: &[Item<T>],
) -> bool {
    if options.len() > MOST_IN_VIEW {
        return menu(ui, field, has_name, value, options);
    }
    if has_name {
        name(ui, field);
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
fn menu<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    field: Field,
    has_name: bool,
    value: &mut T,
    options: &[Item<T>],
) -> bool {
    let mut changed = false;
    let chosen = options.iter().find(|option| option.value == *value);
    let is_beside = has_name && fits_one_line(ui);
    let above = (has_name && !is_beside).then(|| name(ui, field));
    ui.horizontal(|ui| {
        let label = above.or_else(|| is_beside.then(|| name_column(ui, field)));
        let button = ComboBox::from_id_salt(&*field.path())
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
        let mut button = button.response.on_hover_text(words::help(field));
        if let Some(label) = label {
            button = button.labelled_by(label.id);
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
                .id_salt(&*field.path())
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
    use crate::settings::trial_style::TRIAL;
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
            let problem = format!("{} (düzeltilmeli)", group.name);
            let name = if screen.shows(&problem) {
                &problem
            } else {
                group.name
            };
            screen.click(name);
        }
        screen.frame(vec![]);
    }

    /// Turns to another style as the user does it.
    fn set_style(config: &mut ProjectConfig, style: &'static Style) {
        let ball = ball_mut(config);
        let old = ball.arms.style();
        ball.arms.change_style(style, ball.ball_radius);
        ball.follow_style(old);
    }

    fn setting(style: &'static Style, id: &str) -> Field {
        let mut settings = style.settings.iter();
        Field::ArmSetting(settings.find(|setting| setting.id == id).unwrap())
    }

    /// Chooses an option in the menu that shows `now`.
    fn pick(screen: &mut Screen<Editing>, now: &str, next: &str) {
        screen.click(now);
        screen.frame(vec![]);
        screen.click(next);
        screen.frame(vec![]);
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
            Field::Arms,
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
        for style in styles::ALL {
            let mut screen = screen(|config| set_style(config, style));
            open_all(&mut screen);
            assert!(screen.shows("Mod: Top Katlama"));
            assert!(screen.shows("Şans numarası"));
            let ball = ball(screen.state.session.config()).clone();
            for field in GROUPS.iter().flat_map(|group| group.fields(&ball)) {
                let expected = field != Field::SqueezeEffect || style.squeezes;
                assert_eq!(screen.shows(words::label(field)), expected, "{field:?}");
            }
            for option in ["Toplam x2", "Normal", "Cam/Çan", "Çember dolunca"] {
                assert!(screen.shows(option), "{option}");
            }
            // The menu is closed, but what was chosen is explained.
            for &other in styles::ALL {
                assert_eq!(screen.shows(other.name), other == *style);
                assert_eq!(screen.shows(other.description), other == *style);
            }
        }
    }

    /// The names of all settings with a slider, and all sliders, from top to bottom.
    fn names_and_sliders(screen: &Screen<Editing>) -> Vec<(Rect, Rect)> {
        let mut config = screen.state.session.config().clone();
        let ball = ball(&config).clone();
        let mut fields: Vec<_> = GROUPS
            .iter()
            .flat_map(|group| group.fields(&ball))
            .collect();
        fields.retain(|field| {
            let slot = slot(&mut config, *field);
            let has_slider = matches!(slot, Some(Slot::Count(_) | Slot::Number(_)));
            has_slider && screen.shows(words::label(*field))
        });
        let names = fields
            .iter()
            .map(|field| screen.bounds(words::label(*field)));
        let sliders = screen.all_bounds(Role::Slider);
        assert_eq!(names.len(), sliders.len());
        names.zip(sliders).collect()
    }

    #[test]
    fn names_stand_beside_their_sliders() {
        for style in styles::ALL.iter().chain(&[&TRIAL]) {
            let mut screen = screen(|config| set_style(config, style));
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
            editing(|config| fit::resize(ball_mut(config), 18.0)),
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
        for _ in 0..90 {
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
        for style in styles::ALL {
            for at_end in [false, true] {
                let mut screen = screen(|config| {
                    set_style(config, style);
                    let limits = ball(config).clone();
                    for field in config.fields() {
                        match slot(config, field) {
                            Some(Slot::Number(value)) => {
                                let range = number_range(field, &limits);
                                // Not round, so that all decimals are shown.
                                *value = if at_end {
                                    *range.end() * 0.9987
                                } else {
                                    *range.start() + (range.end() - range.start()) * 0.0123
                                };
                            }
                            Some(Slot::Count(value)) if at_end && field == Field::MaxBalls => {
                                *value = *limits::MAX_BALLS.end();
                            }
                            _ => {}
                        }
                    }
                });
                open_all(&mut screen);
                let numbers = screen.all_bounds(Role::SpinButton);
                assert!(numbers.len() > 12, "{numbers:?}");
                for number in numbers {
                    assert_eq!(number.width(), NUMBER_WIDTH);
                    assert!(number.right() <= 360.0);
                }
            }
        }
    }

    #[test]
    fn choosing_another_style_swaps_the_settings() {
        let mut screen = screen(|_| {});
        open_all(&mut screen);
        assert!(screen.shows("Kol sayısı") && !screen.shows("Sıkıştırma süresi"));
        assert!(!screen.shows("Sıkışma etkisi"));
        let arms = |screen: &Screen<Editing>| ball(screen.state.session.config()).arms.clone();
        let mut steps = vec![arms(&screen)];
        for pair in styles::ALL.windows(2) {
            pick(&mut screen, pair[0].name, pair[1].name);
            let radius = ball(screen.state.session.config()).ball_radius;
            let now = arms(&screen);
            assert_eq!(now.style(), pair[1]);
            let cooldown = ball(screen.state.session.config()).ball_cooldown;
            assert_eq!(cooldown, pair[1].ball_cooldown);
            // As long and thick as is good for this style.
            for id in ["length", "thickness"] {
                let start = sekans_config::ArmConfig::new(pair[1], radius);
                assert_eq!(now.number(id), start.number(id), "{id}");
            }
            assert_eq!(screen.state.session.errors(), []);
            assert_eq!(screen.shows("Sıkışma etkisi"), pair[1].squeezes);
            steps.push(now);
        }
        assert!(!screen.shows("Kol sayısı") && screen.shows("Sıkıştırma süresi"));
        // Each choice is one step back.
        while let Some(expected) = steps.pop() {
            assert_eq!(arms(&screen), expected);
            screen.state.session.undo();
        }
        assert!(!screen.state.session.can_undo());
    }

    #[test]
    fn the_menu_explains_every_style_and_works_with_the_keyboard() {
        let mut screen = screen(|_| {});
        open_all(&mut screen);
        let menu = screen.all_bounds(Role::ComboBox)[0];
        while screen.focused() != Some(menu) {
            screen.press(Key::Tab);
        }
        screen.press(Key::Enter);
        screen.frame(vec![]);
        for style in styles::ALL {
            assert!(screen.shows(style.name));
        }
        let second = screen.bounds(styles::ALL[1].name);
        assert!(second.height() > 35.0, "with its description: {second:?}");
        while screen.focused() != Some(second) {
            screen.press(Key::Tab);
        }
        screen.press(Key::Enter);
        let ball = ball(screen.state.session.config());
        assert_eq!(ball.arms.style(), styles::ALL[1]);
    }

    /// Nothing in the panel knows this style.
    #[test]
    fn a_style_that_is_added_later_needs_no_change_here() {
        let styles = Box::leak(Box::new([styles::ALL[0], &TRIAL]));
        let mut state = editing(|_| {});
        state.panel = Panel::with_styles(styles);
        let mut screen = Screen::new(state, draw);
        open_all(&mut screen);
        pick(&mut screen, styles::ALL[0].name, TRIAL.name);
        let arms = |screen: &Screen<Editing>| ball(screen.state.session.config()).arms.clone();
        assert_eq!(arms(&screen).style(), &TRIAL);
        assert!(screen.shows(TRIAL.description) && screen.shows("Sıkışma etkisi"));
        for setting in TRIAL.settings {
            assert!(screen.shows(setting.name), "{setting:?}");
        }
        // Five options are a menu, and what follows them gets its new start value.
        assert!(screen.shows("30 derece") && !screen.shows("Beşinci yol"));
        pick(&mut screen, "Birinci yol", "Beşinci yol");
        assert_eq!(arms(&screen).choice("way"), "e");
        assert!(screen.shows("45 derece"));
        screen.state.session.undo();
        let before = arms(&screen);
        assert_eq!((before.choice("way"), before.number("angle")), ("a", 30.0));

        // Settings that change nothing are hidden, problems are explained and can be repaired.
        let mut config = screen.state.session.config().clone();
        ball_mut(&mut config).arms.set("teeth", 0);
        fit::resize(ball_mut(&mut config), 9.0);
        ball_mut(&mut config).arms.set("reach", 250.0);
        screen.state.session.replace(config);
        screen.frame(vec![]);
        screen.frame(vec![]);
        assert!(!screen.shows("Dişlerin ortaya göre eğimi"));
        assert!(screen.shows("Kollar (düzeltilmeli)"));
        screen.click("191 px yap");
        assert_eq!(arms(&screen).number("reach"), 191.0);
    }

    #[test]
    fn a_new_ball_size_renews_the_arms_in_one_step() {
        for style in styles::ALL {
            let mut screen = screen(|config| {
                set_style(config, style);
                let ball = ball_mut(config);
                (ball.goal, ball.max_balls) = (50, 50);
                ball.arms.set("length", 100.0);
            });
            let before = ball(screen.state.session.config()).clone();
            let shown = Unit::Pixels.format(f64::from(before.ball_radius));
            screen.click(&shown);
            screen.frame(vec![Event::Text("20".to_owned())]);
            screen.press(Key::Enter);
            let after = ball(screen.state.session.config());
            assert_eq!(after.ball_radius, 20.0);
            let start = sekans_config::ArmConfig::new(style, 20.0);
            assert_eq!(after.arms.number("length"), start.number("length"));
            assert_eq!(screen.state.session.errors(), []);
            screen.state.session.undo();
            assert_eq!(ball(screen.state.session.config()), &before);
        }
    }

    #[test]
    fn a_problem_is_shown_and_solved_with_one_click() {
        for style in styles::ALL {
            let mut screen = screen(|config| {
                set_style(config, style);
                fit::resize(ball_mut(config), 18.0);
            });
            let before = ball(screen.state.session.config()).clone();
            let most = before.ball_capacity();
            assert!(screen.shows(&format!("Bu boyutta en fazla {most} top sığar.")));
            assert!(screen.shows("Toplar (düzeltilmeli)"));
            let message = screen.state.session.errors()[0].message.clone();
            assert!(screen.shows(&message));
            // Looking at it changes nothing.
            assert_eq!(screen.state.session.revision(), 0);

            screen.click(&format!("Top sayısını {most} yap"));
            assert_eq!(ball(screen.state.session.config()).goal, most);
            assert_eq!(screen.state.session.errors(), []);
            screen.frame(vec![]);
            assert!(screen.shows("Toplar") && !screen.shows(&message));
        }
    }

    #[test]
    fn a_calm_finale_is_announced_and_can_be_changed() {
        for style in styles::ALL {
            let mut screen = screen(|config| {
                set_style(config, style);
                ball_mut(config).goal = 500;
            });
            open_all(&mut screen);
            let before = ball(screen.state.session.config()).clone();
            let full = before.full_from();
            let warning = format!(
                "Bu ayarlarla sonda patlama olmaz. Çemberin dolması için hedefi en az {full} yap \
                 veya topu büyüt."
            );
            let short = format!("Çember {full} topla dolar; bu hedefle sonda patlama olmaz.");
            let is_announced = |screen: &Screen<Editing>| {
                assert_eq!(screen.shows(&warning), screen.shows(&short));
                screen.shows(&warning)
            };
            let bigger = fit::ways_to_burst(&before)[1].label.clone();
            for button in [&format!("Hedefi {full} yap"), &bigger, "Hedefe ulaşınca"] {
                assert!(is_announced(&screen));
                screen.click(button);
                screen.frame(vec![]);
                assert!(ball(screen.state.session.config()).bursts_at_goal());
                assert_eq!(screen.state.session.errors(), []);
                assert!(!is_announced(&screen) && !screen.shows(&bigger));
                screen.state.session.undo();
                screen.frame(vec![]);
                assert_eq!(ball(screen.state.session.config()), &before);
            }
        }
        let few = BallMultiplierConfig {
            goal: 10,
            ..Default::default()
        };
        let few = note(Field::BurstCondition, &few, true).unwrap();
        assert!(few.text.ends_with(" yap."), "{}", few.text);
        // The start values burst, and problems come first.
        for radius in [None, Some(18.0)] {
            let mut screen = screen(|config| {
                if let Some(radius) = radius {
                    fit::resize(ball_mut(config), radius);
                    ball_mut(config).goal = 100;
                }
            });
            open_all(&mut screen);
            assert_eq!(screen.state.session.errors().is_empty(), radius.is_none());
            let notes = screen.shapes().iter().filter(|shape| match &shape.shape {
                Shape::Text(text) => text.galley.text().contains("patlama olmaz"),
                _ => false,
            });
            assert_eq!(notes.count(), 0, "{radius:?}");
        }
    }

    /// Writes pictures of the panel to the folder in `SEKANS_TEST_PICTURE_FOLDER`, without a window.
    #[test]
    #[ignore = "yalnız bakmak için resim üretir, elle çalıştırılır"]
    fn pictures_of_the_panel() {
        let folder = std::env::var_os("SEKANS_TEST_PICTURE_FOLDER").expect("no folder is given");
        let folder = std::path::PathBuf::from(folder);
        let gpu = sekans_render::Gpu::headless().unwrap();
        // As wide as in the window, with the same margin around it.
        let framed = |config: ProjectConfig| {
            let editing = editing(|start| *start = config);
            Screen::with_width(400.0, editing, |state, ui| {
                let frame = egui::Frame::new().inner_margin(theme::GAP);
                frame.show(ui, |ui| draw(state, ui));
            })
        };
        let save = |config: &ProjectConfig, group: &str, menu: Option<&str>, name: &str| {
            let mut screen = framed(config.clone());
            if group != GROUPS[0].name {
                screen.click(GROUPS[0].name);
                screen.frame(vec![]);
                screen.click(group);
            }
            if let Some(menu) = menu {
                screen.frame(vec![]);
                screen.click(menu);
            }
            for _ in 0..3 {
                screen.frame(vec![]);
            }
            let last = screen.bounds(GROUPS[GROUPS.len() - 1].name).bottom();
            let fields = screen.all_bounds(Role::TextInput).pop().unwrap().bottom();
            let height = last.max(fields) + 40.0;
            screen.save_picture(&gpu, height, &folder.join(format!("{name}.png")));
        };

        let start = ProjectConfig::default();
        for style in styles::ALL {
            for (index, arms) in sekans_config::ArmConfig::variants(style, 10.5)
                .into_iter()
                .enumerate()
            {
                let mut config = start.clone();
                ball_mut(&mut config).arms = arms;
                let name = format!("kollar-{}-{}", style.id, index + 1);
                save(&config, "Kollar", None, &name);
            }
        }
        save(&start, "Kollar", Some(styles::ALL[0].name), "kollar-liste");
        save(&start, "Ses", None, "ses");
        save(&start, "Final ve süre", None, "final-patlamali");
        let mut calm = start;
        ball_mut(&mut calm).goal = 500;
        save(&calm, "Toplar", None, "hedef-patlama-yok");
        save(&calm, "Final ve süre", None, "final-patlama-yok");
    }

    #[test]
    fn numbers_can_be_typed() {
        let mut screen = screen(|_| {});
        let before = ball(screen.state.session.config()).ball_radius;
        screen.click(&Unit::Pixels.format(f64::from(before)));
        screen.frame(vec![Event::Text("7,5".to_owned())]);
        assert_eq!(ball(screen.state.session.config()).ball_radius, before);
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
            ball_mut(config).arms.set("speed", 0.8);
            fit::resize(ball_mut(config), 18.03);
        });
        open_all(&mut screen);
        let before = screen.state.session.config().clone();
        for _ in 0..100 {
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
        for style in styles::ALL {
            let mut ball = BallMultiplierConfig::default();
            ball.arms.change_style(style, ball.ball_radius);
            for radius in [*limits::BALL_RADIUS.start(), 9.0, 18.0, 40.0] {
                fit::resize(&mut ball, radius);
                let most = ball.ball_capacity().min(*limits::MAX_BALLS.end());
                for field in [Field::Goal, Field::MaxBalls] {
                    assert_eq!(count_range(field, &ball), 10..=most);
                }
                let length = number_range(setting(style, "length"), &ball);
                let longest = ball.arms.number("length");
                assert!(length.contains(&longest), "{style:?} {radius}: {length:?}");
            }
        }
    }

    #[test]
    fn small_and_large_counts_can_be_set_with_the_same_slider() {
        let mut screen = screen(|config| {
            let ball = ball_mut(config);
            fit::resize(ball, *limits::BALL_RADIUS.start());
            (ball.goal, ball.max_balls) = (10, 10);
            ball.initial_balls = 1;
        });
        let most = |screen: &Screen<Editing>| ball(screen.state.session.config()).max_balls;
        // Every press of a key moves on, even where one point is less than one ball.
        for _ in 0..200 {
            if screen.focused() == Some(screen.all_bounds(Role::Slider)[1]) {
                break;
            }
            screen.press(Key::Tab);
        }
        for expected in [11, 12] {
            screen.press(Key::ArrowRight);
            assert_eq!(most(&screen), expected);
        }
        let rail = screen.all_bounds(Role::Slider)[1];
        let mut at = |share: f32| {
            screen.click_at(egui::pos2(
                rail.left() + share * rail.width(),
                rail.center().y,
            ));
            most(&screen)
        };
        let quarters = [0.25, 0.5, 0.75].map(&mut at);
        assert!((30..150).contains(&quarters[0]), "{quarters:?}");
        assert!((300..1000).contains(&quarters[1]), "{quarters:?}");
        assert!((2000..8000).contains(&quarters[2]), "{quarters:?}");
        assert_eq!(at(0.0), 10);
        let end = at(1.0);
        assert_eq!(end, ball(screen.state.session.config()).ball_capacity());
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
            let place = screen.bounds("Kalimba");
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
        let mut screen = screen(|config| fit::resize(ball_mut(config), 18.0));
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
