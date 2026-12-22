use std::fmt;
use std::ops::RangeInclusive;

use crate::{ArmConfig, Motion};

/// One way in which the arms look and move.
pub struct Style {
    /// Name in the JSON text. Never change it, or old files no longer open.
    pub id: &'static str,
    /// Turkish name shown to the user.
    pub name: &'static str,
    /// One Turkish sentence.
    pub description: &'static str,
    /// In the order in which they are shown. A setting may only depend on those before it.
    pub settings: &'static [Setting],
    /// Whether balls get caught between the arms. Then [`Motion::mouths`] has to tell where.
    pub squeezes: bool,
    /// Seconds until a ball can multiply at the circle again that suit the style. Together with the
    /// other start values they should give a video of about 40 seconds. Squeezing multiplies the
    /// balls as well, so such styles need more.
    pub ball_cooldown: f32,
    /// Share of the circle that the arms and other solid parts take away from the balls, 0.0..1.0.
    /// The fuller the circle gets, the more it matters.
    pub covered: fn(&Situation) -> f64,
    /// Builds the motion. All settings are valid.
    pub motion: fn(&Situation) -> Box<dyn Motion>,
}

/// One setting of a style.
pub struct Setting {
    /// Name in the JSON text, next to the id of the style. Never change it.
    pub id: &'static str,
    /// Turkish name shown to the user.
    pub name: &'static str,
    /// One Turkish sentence.
    pub description: &'static str,
    /// What it accepts, whatever the other settings are.
    pub kind: Kind,
    /// Start value.
    pub default: fn(&Situation) -> Value,
    /// Upper end of a number where other settings limit it further.
    pub most: Option<fn(&Situation) -> Most>,
    /// Whether it changes anything at the moment.
    pub used: fn(&Situation) -> bool,
    /// Goes back to its start value when one of these changes: ids of other settings of the style,
    /// or [`BALL_RADIUS`](crate::BALL_RADIUS).
    pub follows: &'static [&'static str],
    /// Values that look good, for picking one at random. Empty means the start value.
    pub lively: &'static [Value],
}

/// What a setting accepts.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Count(RangeInclusive<u32>),
    /// Range and Turkish unit.
    Number(RangeInclusive<f32>, &'static str),
    Choice(&'static [Choice]),
}

/// One option of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// Name in the JSON text.
    pub id: &'static str,
    /// Turkish name shown to the user.
    pub name: &'static str,
    /// One Turkish sentence.
    pub description: &'static str,
}

/// Value of a setting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Count(u32),
    Number(f32),
    /// Id of a [`Choice`].
    Choice(&'static str),
}

/// Upper end of a number in a certain situation.
#[derive(Debug, Clone, PartialEq)]
pub struct Most {
    pub value: f32,
    /// Turkish. Goes on after "“Kol uzunluğu” (400 px) fazla: ".
    pub reason: String,
}

/// What a setting may depend on.
#[derive(Debug, Clone, Copy)]
pub struct Situation<'a> {
    /// Radius of every ball in pixels.
    pub ball_radius: f32,
    /// The settings of the same style.
    pub arms: &'a ArmConfig,
}

impl Setting {
    /// A setting that depends on nothing else. The other fields can be replaced.
    pub const fn new(
        id: &'static str,
        name: &'static str,
        description: &'static str,
        kind: Kind,
        default: fn(&Situation) -> Value,
    ) -> Self {
        Self {
            id,
            name,
            description,
            kind,
            default,
            most: None,
            used: |_| true,
            follows: &[],
            lively: &[],
        }
    }
}

impl Situation<'_> {
    /// Value of a whole number. Panics if the style has no such setting.
    pub fn count(&self, id: &str) -> u32 {
        self.arms.count(id)
    }

    /// Value of a number. Panics if the style has no such setting.
    pub fn number(&self, id: &str) -> f32 {
        self.arms.number(id)
    }

    /// Id of the chosen option. Panics if the style has no such setting.
    pub fn choice(&self, id: &str) -> &'static str {
        self.arms.choice(id)
    }
}

impl Kind {
    pub(crate) fn has_type_of(&self, value: Value) -> bool {
        match (self, value) {
            (Self::Count(_), Value::Count(_)) | (Self::Number(..), Value::Number(_)) => true,
            (Self::Choice(choices), Value::Choice(id)) => {
                choices.iter().any(|choice| choice.id == id)
            }
            _ => false,
        }
    }

    /// Any value of the right type.
    pub(crate) fn first(&self) -> Value {
        match self {
            Self::Count(range) => Value::Count(*range.start()),
            Self::Number(range, _) => Value::Number(*range.start()),
            Self::Choice(choices) => Value::Choice(choices[0].id),
        }
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Self::Count(value)
    }
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::Number(value)
    }
}

impl From<&'static str> for Value {
    fn from(id: &'static str) -> Self {
        Self::Choice(id)
    }
}

// There is only one of each, so the place says everything.
impl PartialEq for Style {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Style {}

impl fmt::Debug for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id)
    }
}

impl PartialEq for Setting {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Setting {}

impl fmt::Debug for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id)
    }
}

/// Number with a decimal comma, for messages.
pub fn turkish(value: f32) -> String {
    if value.is_nan() {
        "sayı değil".to_owned()
    } else if value.is_infinite() {
        "sonsuz".to_owned()
    } else {
        value.to_string().replace('.', ",")
    }
}
