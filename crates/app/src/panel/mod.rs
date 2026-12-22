//! The list of settings on the left.

mod unit;
mod words;

use std::ops::RangeInclusive;

use eframe::egui::{self, RichText, Slider, SliderClamping, TextEdit};
use sekans_config::{
    BallMultiplierConfig, COUNT_PLACEHOLDER, Field, ProjectConfig, fill_count, limits,
    styles::{self, Kind},
};

use crate::{
    settings::{Slot, ball, ball_mut, fit, random::Rng, session::Session, slot},
    theme,
};
use unit::Unit;
use words::Choice;

/// Width of the box with the number next to a slider.
const NUMBER_WIDTH: f32 = 96.0;

struct Group {
    name: &'static str,
    /// Shown above the settings.
    intro: Option<&'static str>,
    /// In the order of the panel.
    fields: &'static [Field],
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
        mode_badge(ui);
        ui.add_space(6.0);
        self.seed_row(ui, &mut editor, rng);
        ui.add_space(6.0);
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
        let label = name(ui, Field::Seed);
        ui.horizontal(|ui| {
            let button = "Yeni numara";
            let width = ui.available_width() - 110.0;
            let response = ui
                .add(
                    TextEdit::singleline(&mut self.seed_text)
                        .id(id)
                        .char_limit(20)
                        .desired_width(width),
                )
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
                .button(button)
                .on_hover_text("Rastgele yeni bir şans numarası seçer; başka ayar değişmez.");
            if new.clicked() {
                editor.config.seed = rng.seed();
                editor.edited = Some(Field::Seed);
            }
        });
    }
}

fn mode_badge(ui: &mut egui::Ui) {
    let visuals = &ui.visuals().widgets.active;
    egui::Frame::new()
        .fill(visuals.bg_fill)
        .stroke(visuals.bg_stroke)
        .corner_radius(visuals.corner_radius)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = format!("Mod: {}", Field::BallMultiplier.label());
            ui.label(RichText::new(text).strong());
        })
        .response
        .on_hover_text(words::help(Field::Mode));
}

/// Name of the setting, with the explanation on hovering.
fn name(ui: &mut egui::Ui, field: Field) -> egui::Response {
    ui.label(words::label(field))
        .on_hover_text(words::help(field))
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
    /// Settings after a one-click repair.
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
            RichText::new(group.name)
        } else {
            RichText::new(format!("{} (düzeltilmeli)", group.name))
                .color(ui.visuals().error_fg_color)
        };
        ui.scope(|ui| {
            ui.visuals_mut().collapsing_header_frame = true;
            ui.spacing_mut().interact_size.y = 36.0;
            egui::CollapsingHeader::new(title)
                .id_salt(group.name)
                .default_open(open)
                .show_unindented(ui, |ui| {
                    ui.spacing_mut().interact_size.y = theme::CONTROL_HEIGHT;
                    ui.add_space(4.0);
                    if let Some(intro) = group.intro {
                        ui.label(RichText::new(intro).weak().small());
                    }
                    for field in fields {
                        // A problem is never hidden.
                        if matters(field, ball(self.session.config())) || self.has_error(field) {
                            self.row(ui, field);
                        }
                    }
                    ui.add_space(4.0);
                });
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, field: Field) {
        let limits = ball(&self.config).clone();
        let goal = limits.goal;
        let Some(slot) = slot(&mut self.config, field) else {
            return;
        };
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
            Slot::SpawnRule(value) => choice(ui, field, value),
            Slot::ArmStyle(arms) => {
                let mut style = arms.style();
                let options = styles::ALL.iter().map(|s| (*s, s.name, s.description));
                let changed = options_of(ui, field, &mut style, options);
                if changed {
                    arms.change_style(style, limits.ball_radius);
                }
                changed
            }
            Slot::Option(value, choices) => {
                let options = choices.iter().map(|c| (c.id, c.name, c.description));
                options_of(ui, field, value, options)
            }
            Slot::SqueezeEffect(value) => choice(ui, field, value),
            Slot::Look(value) => choice(ui, field, value),
            Slot::Timbre(value) => choice(ui, field, value),
            Slot::Seed(_) => false,
        };
        if changed {
            self.edited = Some(field);
            let ball = ball_mut(&mut self.config);
            match field {
                Field::BallRadius => ball.arms.renew(styles::BALL_RADIUS, ball.ball_radius),
                Field::ArmSetting(setting) => ball.arms.renew(setting.id, ball.ball_radius),
                _ => {}
            }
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
        ui.add_space(8.0);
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
    let label = name(ui, field);
    let old = unit.show(stored);
    let mut shown = old;
    let (start, end) = (unit.show(*range.start()), unit.show(*range.end()));
    // A value that no longer fits stays until the user changes it.
    let reach = start.min(old)..=end.max(old);

    let response = ui
        .scope(|ui| {
            let rail = ui.available_width() - NUMBER_WIDTH - ui.spacing().item_spacing.x;
            ui.spacing_mut().interact_size.x = NUMBER_WIDTH;
            ui.spacing_mut().slider_width = rail.max(80.0);
            ui.add(
                Slider::new(&mut shown, reach)
                    .clamping(SliderClamping::Edits)
                    .max_decimals(unit.decimals())
                    .custom_formatter(move |shown, _| unit.format(shown))
                    .custom_parser(move |text| unit.parse(text))
                    // While "1000" is typed, "1" and "10" are not meant yet.
                    .update_while_editing(false)
                    .trailing_fill(true),
            )
        })
        .inner
        .labelled_by(label.id)
        .on_hover_text(words::help(field));
    if response.gained_focus() {
        response.scroll_to_me(None);
    }

    // Leaving the box unchanged must not round the value to what the box shows.
    if unit.format(shown) == unit.format(old) {
        return None;
    }
    Some(unit.store(shown).clamp(*range.start(), *range.end()))
}

fn choice<T: Choice>(ui: &mut egui::Ui, field: Field, value: &mut T) -> bool {
    let options = T::ALL.iter().map(|o| (*o, o.name(), o.describe()));
    options_of(ui, field, value, options)
}

/// Options with their names and descriptions.
fn options_of<T: PartialEq>(
    ui: &mut egui::Ui,
    field: Field,
    value: &mut T,
    options: impl Iterator<Item = (T, &'static str, impl Into<String>)>,
) -> bool {
    name(ui, field);
    let mut changed = false;
    for (option, option_name, description) in options {
        changed |= ui.radio_value(value, option, option_name).changed();
        let mut below_name = egui::Margin::ZERO;
        below_name.left = (ui.spacing().icon_width + ui.spacing().icon_spacing) as i8;
        egui::Frame::new().inner_margin(below_name).show(ui, |ui| {
            ui.label(RichText::new(description).weak().small());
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
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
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
    use eframe::egui::{Event, Key};

    use super::*;
    use crate::screen::Screen;

    struct Editing {
        session: Session,
        panel: Panel,
        rng: Rng,
    }

    fn screen(change: impl FnOnce(&mut ProjectConfig)) -> Screen<Editing> {
        let mut config = ProjectConfig::default();
        change(&mut config);
        let editing = Editing {
            session: Session::new(config),
            panel: Panel::new(),
            rng: Rng::new(1),
        };
        Screen::new(editing, |state, ui| {
            state.panel.show(ui, &mut state.session, &mut state.rng);
        })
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
            let mut screen = screen(|config| ball_mut(config).arms.change_style(style, 9.0));
            open_all(&mut screen);
            assert!(screen.shows("Mod: Top Katlama"));
            assert!(screen.shows("Şans numarası"));
            let ball = ball(screen.state.session.config()).clone();
            for field in GROUPS.iter().flat_map(|group| group.fields(&ball)) {
                let expected = field != Field::SqueezeEffect || style.squeezes;
                assert_eq!(screen.shows(words::label(field)), expected, "{field:?}");
            }
            for option in ["Toplam x2", "Makas", "Normal", "Cam/Çan"] {
                assert!(screen.shows(option), "{option}");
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
            ball(screen.state.session.config()).arms.style().id,
            "scissors"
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
            ball_mut(config).arms.set("speed", 0.8);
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
        let length = |ball: &BallMultiplierConfig| {
            let mut settings = ball.arms.style().settings.iter();
            let length = settings.find(|setting| setting.id == "length").unwrap();
            number_range(Field::ArmSetting(length), ball)
        };
        assert_eq!(length(&ball), 60.0..=304.0);
        ball.arms.change_style(styles::find("press").unwrap(), 40.0);
        assert_eq!(length(&ball), 60.0..=337.0);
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
    fn a_new_lucky_number_changes_nothing_else() {
        let mut screen = screen(|_| {});
        screen.click("Yeni numara");
        let mut config = screen.state.session.config().clone();
        assert_ne!(config.seed, 1);
        config.seed = 1;
        assert_eq!(config, ProjectConfig::default());
    }
}
