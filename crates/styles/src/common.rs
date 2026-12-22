//! What several styles share.

use std::f64::consts::PI;

use crate::mouth::{Mouth, MouthShape};
use crate::{Arm, Kind, Most, Setting, Situation, Value, turkish};

/// Center of the circle in video pixels.
pub const CENTER: [f32; 2] = [540.0, 800.0];
/// Inner radius of the circle in pixels.
pub const RADIUS: f32 = 400.0;
/// Area of the circle.
pub(crate) const CIRCLE: f64 = PI * RADIUS as f64 * RADIUS as f64;

/// For [`Setting::follows`]: the size of the balls, which is no setting of a style.
pub const BALL_RADIUS: &str = "ball_radius";

/// Space between circle and arm ends that lets balls pass, in ball diameters. With less, balls get
/// stuck there.
pub(crate) const PASSAGE: f32 = 1.2;
/// The same for lengths that a user chooses.
const TIP_GAP: f64 = 1.2;

/// Length of arms that start at the center.
pub(crate) const fn length(
    default: fn(&Situation) -> Value,
    most: fn(&Situation) -> Most,
) -> Setting {
    Setting {
        most: Some(most),
        follows: &[BALL_RADIUS],
        ..Setting::new(
            "length",
            "Kol uzunluğu",
            "Kolların boyu; toplar ucundan geçebilsin diye en uzun hâli top boyutuna bağlıdır.",
            Kind::Number(60.0..=RADIUS, "px"),
            default,
        )
    }
}

/// Thickness of light arms.
pub(crate) const fn thickness() -> Setting {
    Setting {
        lively: &[
            Value::Number(12.0),
            Value::Number(14.0),
            Value::Number(16.0),
            Value::Number(18.0),
            Value::Number(20.0),
            Value::Number(22.0),
        ],
        ..Setting::new(
            "thickness",
            "Kol kalınlığı",
            "Kolların kalınlığı.",
            Kind::Number(6.0..=40.0, "px"),
            |_| Value::Number(16.0),
        )
    }
}

/// Seconds between two moments at which the arms meet. See also [`Style::ball_cooldown`].
pub(crate) const fn duration(default: fn(&Situation) -> Value) -> Setting {
    Setting::new(
        "duration",
        "Sıkıştırma süresi",
        "İki sıkıştırma arasındaki süre. 2,5 saniyeden uzunsa kollar açık bekler.",
        Kind::Number(1.0..=10.0, "saniye"),
        default,
    )
}

/// Space that has to stay free between the tip of an arm and the circle.
pub(crate) fn tip_gap(situation: &Situation) -> f64 {
    TIP_GAP * 2.0 * f64::from(situation.ball_radius)
}

/// Longest arm from the center whose tip lets balls pass.
pub(crate) fn longest_reach(situation: &Situation) -> f32 {
    (f64::from(RADIUS) - tip_gap(situation)) as f32
}

/// The end of a length at which balls no longer pass the tip.
pub(crate) fn most_for_passing(situation: &Situation, value: f32) -> Most {
    Most {
        value,
        reason: format!(
            "kolun ucu ile çember arasından top geçemez, toplar sıkışır. “Top yarıçapı” {} px iken \
             en fazla {} px olabilir. Kolu kısalt veya top yarıçapını küçült.",
            turkish(situation.ball_radius),
            value.floor()
        ),
    }
}

/// Round length that ends well before the balls get too little room at the tip.
pub(crate) fn round_length(longest: f32) -> f32 {
    /// Pixels.
    const SHORTER: f32 = 10.0;
    ((longest - SHORTER) / 10.0).floor() * 10.0
}

/// Arm from the center to the middle of its round tip.
pub(crate) fn from_center(angle: f64, length: f32, thickness: f32) -> Arm {
    let [x, y] = CENTER;
    let (sin, cos) = angle.sin_cos();
    let end = [x + length * cos as f32, y + length * sin as f32];
    Arm {
        ends: [[x, y], end],
        thickness,
    }
}

/// Space between two arms that start at the center.
pub(crate) fn hinged(
    number: u32,
    direction: [f32; 2],
    half_angle: f64,
    length: f32,
    thickness: f32,
) -> Mouth {
    let (sin, cos) = half_angle.sin_cos();
    Mouth {
        number,
        shape: MouthShape::Hinged {
            direction,
            half_angle: [sin as f32, cos as f32],
            length,
        },
        thickness,
    }
}

/// Share of the circle that this many arms from the center cover together with their hub.
pub(crate) fn covered_by_arms(count: u32, length: f32, thickness: f32, hub_radius: f32) -> f64 {
    let [length, thickness, hub_radius] = [length, thickness, hub_radius].map(f64::from);
    let arms = f64::from(count) * (length - hub_radius).max(0.0) * thickness;
    (arms + PI * hub_radius * hub_radius) / CIRCLE
}

/// Hub that only holds two arms. Short arms have to stick out of it.
pub(crate) fn small_hub(length: f32, thickness: f32) -> f32 {
    (10.0 + thickness / 2.0).min(0.6 * length)
}

/// Seconds that arms take at most to close and open again. In a longer period they stay open for the
/// rest of it: slow arms would carry the balls around and hide them for long.
pub(crate) const LONGEST_STROKE: f64 = 2.5;

/// Where a motion is in its round, 0.0..=1.0.
pub(crate) fn phase(time: f64, period: f64) -> f64 {
    let passed = (time / period).fract();
    if period <= LONGEST_STROKE {
        return passed;
    }
    (passed * period / LONGEST_STROKE).min(1.0)
}

/// One meeting per period. `opens` is the share of the period from which on the arms open.
pub(crate) fn closing_or_opening(
    time: f64,
    period: f64,
    opens: f64,
    mouth: impl Fn(u32) -> Mouth,
) -> [Option<Mouth>; 2] {
    let mouth = mouth((time / period) as u32 + 1);
    if phase(time, period) < opens {
        [Some(mouth), None]
    } else {
        [None, Some(mouth)]
    }
}

/// Moves from open to closed and back, standing still for a moment at both ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Swing {
    pub open: f32,
    pub closed: f32,
}

impl Swing {
    /// Open at time 0, closed after half of the stroke.
    pub fn at(self, time: f64, period: f64) -> f32 {
        /// Seconds that closed arms rest.
        const REST: f64 = 0.1;
        let rest = REST / period.min(LONGEST_STROKE);
        let from_closed = (2.0 * phase(time, period) - 1.0).abs();
        let way = ((from_closed - rest) / (1.0 - rest)).max(0.0);
        let opening = 0.5 - 0.5 * (way * PI).cos();
        self.closed + (self.open - self.closed) * opening as f32
    }
}
