//! "Döner": arms that turn around the center.

use std::f64::consts::TAU;

use crate::common::{
    covered_by_arms, from_center, length, longest_reach, most_for_passing, round_length, thickness,
};
use crate::{Arm, Kind, Motion, Setting, Situation, Style, Value};

pub(crate) static STYLE: Style = Style {
    id: "spin",
    name: "Döner",
    description: "Kollar ortadaki göbeğin etrafında döner ve topları savurur.",
    settings: &[
        Setting {
            lively: &[
                Value::Count(3),
                Value::Count(4),
                Value::Count(5),
                Value::Count(6),
                Value::Count(7),
                Value::Count(8),
            ],
            ..Setting::new(
                "count",
                "Kol sayısı",
                "Ortadan çıkan kolların sayısı; 0 seçilirse kol olmaz.",
                Kind::Count(0..=12),
                |_| Value::Count(6),
            )
        },
        Setting {
            used: has_arms,
            lively: &[
                Value::Number(-1.4),
                Value::Number(-1.1),
                Value::Number(-0.8),
                Value::Number(-0.5),
                Value::Number(0.5),
                Value::Number(0.8),
                Value::Number(1.1),
                Value::Number(1.4),
            ],
            // Clockwise on screen.
            ..Setting::new(
                "speed",
                "Kol dönüşü",
                "Kolların dönüş hızı; eksi değerler ters yöne döndürür, 0 durdurur.",
                Kind::Number(-5.0..=5.0, "rad/s"),
                |_| Value::Number(0.8),
            )
        },
        Setting {
            used: has_arms,
            ..length(
                |situation| Value::Number(round_length(longest_reach(situation))),
                |situation| most_for_passing(situation, longest_reach(situation)),
            )
        },
        Setting {
            used: has_arms,
            ..thickness()
        },
    ],
    squeezes: false,
    ball_cooldown: 0.45,
    covered: |situation| {
        let [length, thickness] = ["length", "thickness"].map(|id| situation.number(id));
        let hub = hub_radius(length, thickness);
        covered_by_arms(situation.count("count"), length, thickness, hub)
    },
    motion: |situation| {
        let length = situation.number("length");
        let thickness = situation.number("thickness");
        Box::new(Spin {
            count: situation.count("count"),
            speed: f64::from(situation.number("speed")),
            length: length - thickness / 2.0,
            thickness,
            hub_radius: hub_radius(length, thickness),
        })
    },
};

/// Short arms have to stick out of it.
fn hub_radius(length: f32, thickness: f32) -> f32 {
    (28.0 + thickness / 2.0).min(0.6 * length)
}

fn has_arms(situation: &Situation) -> bool {
    situation.count("count") > 0
}

#[derive(Debug)]
struct Spin {
    count: u32,
    /// Radians per second.
    speed: f64,
    /// To the middle of the round tip.
    length: f32,
    thickness: f32,
    hub_radius: f32,
}

impl Motion for Spin {
    fn place(&self, time: f64, arms: &mut Vec<Arm>) {
        let start = (self.speed * time).rem_euclid(TAU);
        arms.clear();
        arms.extend((0..self.count).map(|arm| {
            let angle = start + TAU * f64::from(arm) / f64::from(self.count);
            from_center(angle, self.length, self.thickness)
        }));
    }

    fn hub_radius(&self) -> f32 {
        self.hub_radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArmConfig, CENTER};

    #[test]
    fn the_arms_turn_clockwise_and_are_spread_evenly() {
        let motion = ArmConfig::new(&STYLE, 9.0).motion(9.0);
        let mut arms = Vec::new();
        for time in [0.0, 1.0, 100.0] {
            motion.place(time, &mut arms);
            assert_eq!(arms.len(), 6);
            for (number, arm) in arms.iter().enumerate() {
                assert_eq!((arm.ends[0], arm.thickness), (CENTER, 16.0));
                let angle = 0.8 * time + number as f64 * TAU / 6.0;
                let end = [
                    540.0 + 352.0 * angle.cos() as f32,
                    800.0 + 352.0 * angle.sin() as f32,
                ];
                assert!((arm.ends[1][0] - end[0]).hypot(arm.ends[1][1] - end[1]) < 0.01);
            }
        }
        assert_eq!(motion.hub_radius(), 36.0);
        // 6 arms of 324 x 16 px and the hub.
        assert!((ArmConfig::new(&STYLE, 9.0).covered(9.0) - 0.0700).abs() < 1e-4);
        assert_eq!(motion.mouths(1.0), [None, None]);
    }

    #[test]
    fn without_arms_nothing_else_matters() {
        let mut arms = ArmConfig::new(&STYLE, 9.0);
        let used = |arms: &ArmConfig| {
            let used = STYLE
                .settings
                .iter()
                .filter(|setting| arms.uses(setting, 9.0));
            used.count()
        };
        assert_eq!(used(&arms), 4);
        arms.set("count", 0u32);
        assert_eq!(used(&arms), 1);
    }
}
