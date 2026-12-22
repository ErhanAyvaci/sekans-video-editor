//! What every style has to fulfil. A new one is tested without changing anything here.

use std::collections::BTreeSet;

use crate::{
    ALL, Arm, ArmConfig, BALL_RADIUS, CENTER, Kind, Mouth, RADIUS, Setting, Style, Value, find,
};

const RADII: [f32; 4] = [2.0, 9.0, 18.0, 40.0];

fn variants() -> impl Iterator<Item = ArmConfig> {
    ALL.iter().flat_map(|style| ArmConfig::variants(style, 9.0))
}

/// Smallest, usual and largest value of a setting.
fn values(arms: &ArmConfig, setting: &Setting, radius: f32) -> Vec<Value> {
    let start = arms.start_value(setting, radius);
    match &setting.kind {
        Kind::Count(range) => vec![
            Value::Count(*range.start()),
            start,
            Value::Count(*range.end()),
        ],
        Kind::Number(..) => {
            let (low, high) = arms.number_range(setting, radius).unwrap().into_inner();
            vec![Value::Number(low), start, Value::Number(high)]
        }
        // Each choice is a variant of its own.
        Kind::Choice(_) => vec![arms.get(setting.id).unwrap()],
    }
}

/// Every combination of them.
fn all_sizes() -> impl Iterator<Item = (ArmConfig, f32)> {
    variants().flat_map(|variant| {
        RADII.into_iter().flat_map(move |radius| {
            let mut all = vec![variant.clone()];
            for setting in variant.style().settings {
                all = all
                    .iter()
                    .flat_map(|arms| {
                        values(arms, setting, radius).into_iter().map(|value| {
                            let mut arms = arms.clone();
                            arms.set(setting.id, value);
                            arms
                        })
                    })
                    .collect();
            }
            all.into_iter().map(move |arms| (arms, radius))
        })
    })
}

fn place(arms: &ArmConfig, radius: f32, time: f64) -> Vec<Arm> {
    let mut out = Vec::new();
    arms.motion(radius).place(time, &mut out);
    out
}

#[test]
fn ids_and_words_are_usable() {
    let mut ids = BTreeSet::new();
    for style in ALL {
        assert!(ids.insert(style.id), "{style:?} is there twice");
        assert_eq!(find(style.id), Some(*style));
        assert!(!style.name.is_empty() && style.description.ends_with('.'));
        let mut settings = BTreeSet::from(["style"]);
        for setting in style.settings {
            assert!(
                settings.insert(setting.id),
                "{style:?}: {setting:?} is there twice"
            );
            assert!(!setting.name.is_empty() && setting.description.ends_with('.'));
            for id in setting.follows {
                let exists = *id == BALL_RADIUS || style.settings.iter().any(|s| s.id == *id);
                assert!(exists, "{setting:?} follows {id}");
            }
            if let Kind::Choice(choices) = setting.kind {
                assert!(choices.len() > 1);
                assert!(
                    choices
                        .iter()
                        .all(|c| !c.name.is_empty() && c.description.ends_with('.'))
                );
            }
        }
    }
    assert_eq!(find("yok"), None);
}

#[test]
fn start_values_and_lively_values_are_valid() {
    for variant in variants() {
        for radius in (20..=400).map(|tenths| tenths as f32 / 10.0) {
            let mut arms = variant.clone();
            arms.renew(BALL_RADIUS, radius);
            // Fails if a setting depends on one after it, or does not follow what it depends on.
            for (setting, value) in arms.iter() {
                if !matches!(setting.kind, Kind::Choice(_)) {
                    assert_eq!(value, arms.start_value(setting, radius), "{setting:?}");
                }
                let valid = |value: Value| match (&setting.kind, value) {
                    (Kind::Count(range), Value::Count(value)) => range.contains(&value),
                    (Kind::Number(..), Value::Number(value)) => {
                        arms.number_range(setting, radius).unwrap().contains(&value)
                    }
                    (kind, value) => kind.has_type_of(value),
                };
                assert!(valid(value), "{arms:?}, {radius} px");
                assert!(
                    setting.lively.iter().all(|value| valid(*value)),
                    "{setting:?}"
                );
            }
        }
        assert!((0.0..0.5).contains(&variant.covered(9.0)));
    }
}

#[test]
fn an_unusable_ball_radius_gives_no_second_problem() {
    for style in ALL {
        for radius in [f32::NAN, f32::INFINITY, -3.0, 0.0, 1e30] {
            for (setting, value) in ArmConfig::new(style, radius).iter() {
                if let (Kind::Number(range, _), Value::Number(value)) = (&setting.kind, value) {
                    assert!(range.contains(&value), "{style:?}, {setting:?}: {value}");
                }
            }
        }
    }
}

#[test]
fn arms_stay_inside_of_the_circle_and_above_the_floor() {
    for (config, radius) in all_sizes() {
        let motion = config.motion(radius);
        let mut arms = Vec::new();
        motion.place(0.0, &mut arms);
        let count = arms.len();
        for tick in 0..60 {
            motion.place(f64::from(tick) * 0.0337, &mut arms);
            assert_eq!(arms.len(), count);
            for arm in &arms {
                for end in arm.ends {
                    let distance = (end[0] - CENTER[0]).hypot(end[1] - CENTER[1]);
                    let outermost = distance + arm.thickness / 2.0;
                    assert!(
                        outermost <= RADIUS - 1.9,
                        "{outermost} px, {config:?}, {radius}"
                    );
                    if let Some(floor) = motion.floor() {
                        // Closed faces may overlap by one pixel to hide the seam.
                        assert!(end[1] + arm.thickness / 2.0 <= floor + 1.01);
                    }
                }
            }
        }
    }
}

#[test]
fn no_arm_ever_jumps_or_changes_its_speed_suddenly() {
    const DT: f64 = 1.0 / 960.0;
    for config in variants() {
        let motion = config.motion(9.0);
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut last: Option<Vec<[f32; 2]>> = None;
        for tick in 0..5000 {
            let time = f64::from(tick) * DT;
            motion.place(time, &mut before);
            motion.place(time + DT, &mut after);
            let speeds: Vec<[f32; 2]> = before
                .iter()
                .zip(&after)
                .flat_map(|(a, b)| {
                    [0, 1].map(|end| [0, 1].map(|x| (b.ends[end][x] - a.ends[end][x]) / DT as f32))
                })
                .collect();
            for (old, new) in last.iter().flatten().zip(&speeds) {
                let change = (new[0] - old[0]).hypot(new[1] - old[1]);
                assert!(change < 25.0, "{change} px/s in one step, {config:?}");
            }
            last = Some(speeds);
        }
    }
}

/// Smallest width during the first meeting.
fn first_meeting(config: &ArmConfig, along: f32) -> f32 {
    let motion = config.motion(9.0);
    let mut narrowest = f32::MAX;
    for tick in 0..2000 {
        let time = f64::from(tick) * 0.005;
        let [closing, opening] = motion.mouths(time);
        let first = |mouth: &Mouth| mouth.number == 1;
        if let Some(mouth) = closing.filter(first).or(opening.filter(first)) {
            narrowest = narrowest.min(mouth.width(along));
        }
    }
    narrowest
}

#[test]
fn arms_that_squeeze_close_completely_and_open_far_enough() {
    for (config, radius) in all_sizes() {
        let [closing, opening] = config.motion(radius).mouths(0.0);
        assert_eq!(closing.is_some(), config.style().squeezes, "{config:?}");
        assert_eq!(opening, None, "nothing has met before the start");
        let Some(closing) = closing else { continue };
        assert_eq!(closing.number, 1);
        // The end of the shortest arms is 40 px from the center.
        let least = (2.0 * radius).min(18.0);
        assert!(closing.width(30.0) > least, "{config:?}");
    }
    for config in variants().filter(|config| config.style().squeezes) {
        for along in [0.0, 80.0, 160.0] {
            let width = first_meeting(&config, along);
            assert!(width <= 0.0, "{width} px are open, {config:?}");
        }
    }
}

#[test]
fn meetings_are_counted() {
    for config in variants().filter(|config| config.style().squeezes) {
        let motion = config.motion(9.0);
        // The numbers rise by one, and every meeting opens after it has closed.
        let (mut closing, mut opening) = (1, 0);
        for tick in 0..4000 {
            let mouths = motion.mouths(f64::from(tick) * 0.005);
            let [now_closing, now_opening] = mouths.map(|mouth| mouth.map(|m| m.number));
            if let Some(number) = now_closing {
                assert!(number == closing || number == closing + 1, "{config:?}");
                closing = number;
            }
            if let Some(number) = now_opening {
                assert!(number == opening || number == opening + 1, "{config:?}");
                assert!(number <= closing);
                opening = number;
            }
        }
        assert!(opening >= 4, "{config:?}: {opening}");
    }
}

#[test]
fn everything_solid_is_drawn() {
    for config in variants() {
        let motion = config.motion(9.0);
        for time in [0.0, 0.5, 1.0] {
            let arms = place(&config, 9.0, time);
            let mut parts = Vec::new();
            motion.parts(time, &arms, &mut parts);
            let least = arms.len() + usize::from(motion.hub_radius() > 0.0);
            assert!(parts.len() >= least, "{config:?}");
            assert!(
                parts
                    .iter()
                    .all(|part| (0.0..=1.0).contains(&part.pressure))
            );
        }
    }
}

fn style(id: &str) -> &'static Style {
    find(id).unwrap()
}

#[test]
fn changing_a_value_renews_those_that_follow_it() {
    let mut arms = ArmConfig::new(style("press"), 9.0);
    arms.set("length", 300.0);
    arms.change("thickness", 50.0, 9.0);
    assert_eq!(
        arms.number("length"),
        300.0,
        "nothing follows the thickness"
    );
    arms.change("direction", "from_sides", 9.0);
    assert_eq!(
        (arms.number("length"), arms.number("thickness")),
        (690.0, 50.0)
    );
    arms.renew(BALL_RADIUS, 40.0);
    assert!(arms.number("length") < 600.0);
}

#[test]
fn another_style_keeps_only_what_means_the_same() {
    let mut arms = ArmConfig::new(style("scissors"), 9.0);
    arms.set("duration", 4.0);
    arms.set("thickness", 20.0);
    arms.set("length", 200.0);
    arms.change_style(style("opposed"), 9.0);
    let values = |arms: &ArmConfig| ["duration", "thickness", "length"].map(|id| arms.number(id));
    assert_eq!(values(&arms), [4.0, 20.0, 320.0]);
    // The plates of a press are much thicker, and its duration follows the direction.
    arms.change_style(style("press"), 9.0);
    assert_eq!(values(&arms), [3.5, 44.0, 400.0]);
    arms.change_style(style("spin"), 9.0);
    assert_eq!(arms, ArmConfig::new(style("spin"), 9.0));
}

#[test]
fn the_usual_sizes() {
    let styles = ["spin", "opposed", "scissors", "press"].map(style);
    let sizes: Vec<_> = styles
        .into_iter()
        .flat_map(|style| ArmConfig::variants(style, 9.0))
        .map(|arms| {
            let length = arms
                .style()
                .settings
                .iter()
                .find(|s| s.id == "length")
                .unwrap();
            let most = arms.most(length, 9.0).unwrap().value;
            (arms.number("length"), most, arms.number("thickness"))
        })
        .collect();
    assert_eq!(
        sizes,
        [
            (360.0, 378.4, 16.0),
            (320.0, 320.0, 16.0),
            (360.0, 378.4, 16.0),
            (400.0, 485.0, 44.0),
            (690.0, 706.0, 44.0),
        ]
    );
}

#[test]
#[should_panic(expected = "cannot be")]
fn a_value_of_the_wrong_type_is_a_mistake_of_the_caller() {
    ArmConfig::new(style("spin"), 9.0).set("count", 3.0);
}
