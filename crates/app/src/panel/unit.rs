//! How numbers are written for the user: decimal comma, familiar units.

use sekans_config::{Field, styles::Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    None,
    Pixels,
    PixelsPerSecond,
    Seconds,
    /// Stored as a share of one.
    Percent,
    /// Stored as radians per second.
    TurnsPerMinute,
    /// Stored as a share of one, shown as "2x".
    Times,
    /// Whatever else a style of the arms measures.
    Other {
        name: &'static str,
        decimals: usize,
    },
}

impl Unit {
    pub fn of(field: Field) -> Self {
        match field {
            Field::BallRadius => Self::Pixels,
            Field::MaxSpeed | Field::MinImpactSpeed => Self::PixelsPerSecond,
            Field::BallCooldown | Field::TimeLimit => Self::Seconds,
            Field::Bounce
            | Field::Volume
            | Field::HitVolume
            | Field::MilestoneVolume
            | Field::FinaleVolume => Self::Percent,
            Field::ArmSetting(setting) => match &setting.kind {
                Kind::Number(_, "px") => Self::Pixels,
                Kind::Number(_, "saniye") => Self::Seconds,
                Kind::Number(_, "rad/s") => Self::TurnsPerMinute,
                Kind::Number(range, name) => Self::Other {
                    name,
                    decimals: match range.end() - range.start() {
                        100.0.. => 0,
                        10.0.. => 1,
                        _ => 2,
                    },
                },
                _ => Self::None,
            },
            _ => Self::None,
        }
    }

    /// Shown value of a stored one.
    pub fn show(self, stored: f64) -> f64 {
        stored * self.scale()
    }

    /// Stored value of a shown one, on the grid of the shown decimals.
    pub fn store(self, shown: f64) -> f64 {
        let grid = 10_f64.powi(self.decimals() as i32);
        (shown * grid).round() / grid / self.scale()
    }

    /// The largest value up to this stored one that is written without a needless fraction.
    pub fn round_down(self, stored: f64) -> f64 {
        let shown = self.show(stored);
        let grid = if shown >= 10.0 {
            1.0
        } else {
            10_f64.powi(self.decimals() as i32)
        };
        (shown * grid).floor() / grid / self.scale()
    }

    fn scale(self) -> f64 {
        match self {
            Self::Percent => 100.0,
            Self::TurnsPerMinute => 60.0 / std::f64::consts::TAU,
            _ => 1.0,
        }
    }

    pub fn decimals(self) -> usize {
        match self {
            Self::Pixels | Self::TurnsPerMinute => 1,
            Self::Seconds | Self::Times => 2,
            Self::Other { decimals, .. } => decimals,
            _ => 0,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::None | Self::Percent => "",
            Self::Pixels => "px",
            Self::PixelsPerSecond => "px/sn",
            Self::Seconds => "sn",
            Self::TurnsPerMinute => "tur/dk",
            Self::Times => "x",
            Self::Other { name, .. } => name,
        }
    }

    pub fn format(self, shown: f64) -> String {
        let mut number = format!("{shown:.*}", self.decimals());
        if number.contains('.') {
            number.truncate(number.trim_end_matches('0').trim_end_matches('.').len());
        }
        if number == "-0" {
            number.remove(0);
        }
        let number = number.replace('.', ",");
        match self {
            Self::Percent => format!("%{number}"),
            Self::Times => format!("{number}x"),
            _ if self.suffix().is_empty() => number,
            _ => format!("{number} {}", self.suffix()),
        }
    }

    /// Reads what the user typed, with or without the unit.
    pub fn parse(self, text: &str) -> Option<f64> {
        let text = text.trim().trim_start_matches('%').trim_end_matches('%');
        let text = text.strip_suffix(self.suffix()).unwrap_or(text);
        let text: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == '−' { '-' } else { c })
            .collect();
        // Refuses "nan", "inf" and "1e9", which the standard library would read.
        if !text
            .chars()
            .all(|c| c.is_ascii_digit() || "-+.,".contains(c))
        {
            return None;
        }
        let groups_thousands = self.decimals() == 0
            && text.contains('.')
            && text
                .split(',')
                .next()?
                .split('.')
                .skip(1)
                .all(|g| g.len() == 3);
        let text = if groups_thousands {
            text.replace('.', "")
        } else {
            text
        };
        text.replace(',', ".").parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEGREES: Unit = Unit::Other {
        name: "derece",
        decimals: 1,
    };

    #[test]
    fn numbers_are_written_the_turkish_way() {
        for (unit, stored, text) in [
            (Unit::None, 1000.0, "1000"),
            (Unit::Pixels, 9.0, "9 px"),
            (Unit::Pixels, 9.55, "9,6 px"),
            (Unit::PixelsPerSecond, 1600.0, "1600 px/sn"),
            (Unit::Seconds, 0.25, "0,25 sn"),
            (Unit::Seconds, 45.0, "45 sn"),
            (Unit::Percent, f64::from(0.9_f32), "%90"),
            (Unit::Times, 0.25, "0,25x"),
            (Unit::TurnsPerMinute, f64::from(0.8_f32), "7,6 tur/dk"),
            (Unit::TurnsPerMinute, -0.0001, "0 tur/dk"),
            (DEGREES, 12.34, "12,3 derece"),
        ] {
            assert_eq!(unit.format(unit.show(stored)), text);
        }
    }

    #[test]
    fn typed_numbers_are_understood() {
        for (unit, text, shown) in [
            (Unit::None, "1000", Some(1000.0)),
            (Unit::None, " 1.000 ", Some(1000.0)),
            (Unit::PixelsPerSecond, "1.600 px/sn", Some(1600.0)),
            (Unit::PixelsPerSecond, "99.5", Some(99.5)),
            (Unit::Pixels, "9,5 px", Some(9.5)),
            (Unit::Pixels, "9.5px", Some(9.5)),
            (Unit::Seconds, "0.250", Some(0.25)),
            (Unit::Percent, "%85", Some(85.0)),
            (Unit::Percent, "85 %", Some(85.0)),
            (Unit::TurnsPerMinute, "−7,6", Some(-7.6)),
            (DEGREES, "12,5 derece", Some(12.5)),
            (Unit::None, "nan", None),
            (Unit::None, "inf", None),
            (Unit::None, "1e9", None),
            (Unit::None, "", None),
            (Unit::None, "çok", None),
        ] {
            assert_eq!(unit.parse(text), shown, "{text}");
        }
    }

    #[test]
    fn what_is_shown_can_be_typed_back() {
        for field in Field::ALL {
            let unit = Unit::of(field);
            for shown in [-12.5, 0.0, 0.3, 7.0, 42.0, 1234.0] {
                let text = unit.format(shown);
                let parsed = unit.parse(&text).unwrap();
                assert_eq!(unit.format(parsed), text);
                assert_eq!(unit.format(unit.show(unit.store(parsed))), text);
            }
        }
    }
}
