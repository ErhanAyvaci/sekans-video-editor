//! "Karşılıklı": two arms that turn in opposite directions and meet at the bottom and at the top.

use std::f64::consts::{PI, TAU};

use crate::common::{
    LONGEST_STROKE, covered_by_arms, duration, from_center, hinged, length, longest_reach,
    most_for_passing, phase, round_length, small_hub, thickness,
};
use crate::{Arm, Most, Motion, Mouth, Situation, Style, Value};

/// Longest arms, in pixels. They sweep the whole circle before each meeting, and only what lies
/// beyond their tips gets away. With 340 px a quarter of 1000 balls is between them at once and
/// cannot be seen, with 320 px an eighth.
const REACH: f32 = 320.0;

pub(crate) static STYLE: Style = Style {
    id: "opposed",
    name: "Karşılıklı",
    description: "Ortadan çıkan iki kol ters yönlere döner ve her buluşmada birleşir; arada \
                  sıkışan toptan 2 yeni top doğar.",
    settings: &[
        duration(|_| Value::Number(3.0)),
        length(
            |situation| {
                // Ends far from the circle anyway.
                let longest = longest_reach(situation);
                Value::Number(round_length(longest).min(REACH).min(longest))
            },
            most_length,
        ),
        thickness(),
    ],
    squeezes: true,
    ball_cooldown: 2.0,
    covered: |situation| {
        let [length, thickness] = ["length", "thickness"].map(|id| situation.number(id));
        covered_by_arms(2, length, thickness, small_hub(length, thickness))
    },
    motion: |situation| {
        let length = situation.number("length");
        let thickness = situation.number("thickness");
        Box::new(Opposed {
            length: length - thickness / 2.0,
            thickness,
            period: f64::from(situation.number("duration")),
            hub_radius: small_hub(length, thickness),
        })
    },
};

fn most_length(situation: &Situation) -> Most {
    let to_circle = longest_reach(situation);
    // Then smaller balls would not help.
    if to_circle > REACH && situation.number("length") <= to_circle {
        return Most {
            value: REACH,
            reason: format!(
                "karşılıklı kollar her buluşmada topların çoğunu arada bırakır, çember boş görünür. \
                 En fazla {REACH} px olabilir. Kolu kısalt."
            ),
        };
    }
    most_for_passing(situation, to_circle.min(REACH))
}

#[derive(Debug)]
struct Opposed {
    /// To the middle of the round tip.
    length: f32,
    thickness: f32,
    /// Seconds from one meeting to the next.
    period: f64,
    hub_radius: f32,
}

impl Opposed {
    /// Half turns, which meet at every whole number. They start between two meetings and slow down
    /// until they stand still for a moment at each. In long periods they also rest between them.
    fn turns(&self, time: f64) -> f64 {
        let slowly = |turns: f64| turns - (turns * TAU).sin() / TAU;
        if self.period <= LONGEST_STROKE {
            return slowly(0.5 + time / self.period);
        }
        let halves = 2.0 * phase(time, self.period);
        let whole = halves.floor();
        0.5 + (time / self.period).floor() + (whole + slowly(halves - whole)) / 2.0
    }
}

impl Motion for Opposed {
    fn place(&self, time: f64, arms: &mut Vec<Arm>) {
        // The first one starts on the right and turns clockwise.
        let angle = PI * (self.turns(time) - 1.0);
        arms.clear();
        arms.extend(
            [1.0, -1.0]
                .map(|side| from_center(PI / 2.0 + side * angle, self.length, self.thickness)),
        );
    }

    fn mouths(&self, time: f64) -> [Option<Mouth>; 2] {
        let turns = self.turns(time);
        let last = turns.floor();
        [last + 1.0, last].map(|meeting| {
            // The first meeting is at the bottom, the second at the top.
            let is_down = meeting.rem_euclid(2.0) == 1.0;
            let direction = if is_down { [0.0, 1.0] } else { [0.0, -1.0] };
            let half_angle = PI * (meeting - turns).abs();
            // Nothing has met before the first meeting.
            (meeting >= 1.0).then(|| {
                hinged(
                    meeting as u32,
                    direction,
                    half_angle,
                    self.length,
                    self.thickness,
                )
            })
        })
    }

    fn hub_radius(&self) -> f32 {
        self.hub_radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ArmConfig;

    #[test]
    fn the_arms_already_close_again_while_they_open_on_the_other_side() {
        let motion = ArmConfig::new(&STYLE, 9.0).motion(9.0);
        let numbers = motion
            .mouths(1.5)
            .map(|mouth| mouth.map(|mouth| mouth.number));
        assert_eq!(numbers, [Some(2), Some(1)]);
    }

    #[test]
    fn long_arms_are_refused_for_the_right_reason() {
        let most = |length: f32, ball_radius| {
            let mut arms = ArmConfig::new(&STYLE, ball_radius);
            arms.set("length", length);
            arms.most(&STYLE.settings[1], ball_radius).unwrap()
        };
        assert_eq!(
            [2.0, 9.0, 30.0].map(|radius| most(300.0, radius).value),
            [320.0; 3]
        );
        assert!(most(340.0, 9.0).reason.contains("çember boş görünür"));
        assert!(most(390.0, 9.0).reason.contains("top yarıçapını küçült"));
        // The gap for the largest balls needs even more room.
        assert_eq!(most(300.0, 40.0).value, 304.0);
        assert!(most(310.0, 40.0).reason.contains("top yarıçapını küçült"));
    }
}
