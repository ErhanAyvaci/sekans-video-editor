//! "Makas": two arms that hang from the center like an open pair of scissors.

use std::f64::consts::PI;

use crate::common::{
    Swing, closing_or_opening, covered_by_arms, duration, from_center, hinged, length,
    longest_reach, most_for_passing, round_length, small_hub, thickness,
};
use crate::{Arm, Motion, Mouth, Style, Value};

/// Distance between the middle lines of closed arms, as a share of their thickness. Below 1 they
/// overlap a little, so that they look like one.
const CLOSED: f32 = 0.8;

pub(crate) static STYLE: Style = Style {
    id: "scissors",
    name: "Makas",
    description: "Ortadan çıkan iki kol kapanıp açılır; arada sıkışan toptan 2 yeni top doğar.",
    settings: &[
        duration(|_| Value::Number(3.0)),
        length(
            |situation| Value::Number(round_length(longest_reach(situation))),
            |situation| most_for_passing(situation, longest_reach(situation)),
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
        let half = thickness / 2.0;
        let to_tip = length - half;
        Box::new(Scissors {
            length: to_tip,
            thickness,
            angle: Swing {
                open: 80f32.to_radians(),
                closed: (CLOSED * half / to_tip).asin(),
            },
            period: f64::from(situation.number("duration")),
            hub_radius: small_hub(length, thickness),
        })
    },
};

#[derive(Debug)]
struct Scissors {
    /// To the middle of the round tip.
    length: f32,
    thickness: f32,
    /// Between the vertical and each arm.
    angle: Swing,
    period: f64,
    hub_radius: f32,
}

impl Motion for Scissors {
    fn place(&self, time: f64, arms: &mut Vec<Arm>) {
        let angle = f64::from(self.angle.at(time, self.period));
        arms.clear();
        arms.extend(
            [1.0, -1.0]
                .map(|side| from_center(PI / 2.0 + side * angle, self.length, self.thickness)),
        );
    }

    fn mouths(&self, time: f64) -> [Option<Mouth>; 2] {
        let half_angle = f64::from(self.angle.at(time, self.period));
        closing_or_opening(time, self.period, 0.5, |number| {
            hinged(number, [0.0, 1.0], half_angle, self.length, self.thickness)
        })
    }

    fn hub_radius(&self) -> f32 {
        self.hub_radius
    }
}
