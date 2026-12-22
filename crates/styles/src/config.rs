use std::ops::RangeInclusive;

use crate::{Kind, Most, Motion, Setting, Situation, Style, Value};

/// A style and the values of its settings.
///
/// The values can be set freely within their type; whoever uses them has to check their ranges.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmConfig {
    style: &'static Style,
    /// In the order of the settings of the style.
    values: Vec<Value>,
}

impl ArmConfig {
    /// The start values of a style.
    pub fn new(style: &'static Style, ball_radius: f32) -> Self {
        let mut arms = Self {
            style,
            values: style.settings.iter().map(|s| s.kind.first()).collect(),
        };
        // In order, because a setting may depend on those before it.
        for index in 0..style.settings.len() {
            arms.values[index] = arms.start_value(&style.settings[index], ball_radius);
        }
        arms
    }

    pub fn style(&self) -> &'static Style {
        self.style
    }

    /// All settings of the style with their values.
    pub fn iter(&self) -> impl Iterator<Item = (&'static Setting, Value)> {
        self.style.settings.iter().zip(self.values.iter().copied())
    }

    /// `None` if the style has no setting with this id.
    pub fn get(&self, id: &str) -> Option<Value> {
        self.index(id).map(|index| self.values[index])
    }

    /// Value of a whole number. Panics if the style has no such setting.
    pub fn count(&self, id: &str) -> u32 {
        match self.get(id) {
            Some(Value::Count(value)) => value,
            other => panic!("“{id}” of {:?} is not a count: {other:?}", self.style),
        }
    }

    /// Value of a number. Panics if the style has no such setting.
    pub fn number(&self, id: &str) -> f32 {
        match self.get(id) {
            Some(Value::Number(value)) => value,
            other => panic!("“{id}” of {:?} is not a number: {other:?}", self.style),
        }
    }

    /// Id of the chosen option. Panics if the style has no such setting.
    pub fn choice(&self, id: &str) -> &'static str {
        match self.get(id) {
            Some(Value::Choice(value)) => value,
            other => panic!("“{id}” of {:?} is not a choice: {other:?}", self.style),
        }
    }

    /// Sets one value and nothing else. Panics if the style has no such setting, or if it is of
    /// another type.
    pub fn set(&mut self, id: &str, value: impl Into<Value>) {
        let value = value.into();
        let setting = self
            .index(id)
            .map(|index| (index, &self.style.settings[index]));
        match setting {
            Some((index, setting)) if setting.kind.has_type_of(value) => self.values[index] = value,
            _ => panic!("“{id}” of {:?} cannot be {value:?}", self.style),
        }
    }

    /// Place of a value, to change it like [`set`](Self::set). Must stay of the same type.
    pub fn value_mut(&mut self, id: &str) -> Option<&mut Value> {
        self.index(id).map(|index| &mut self.values[index])
    }

    /// The user changes one value: those that follow it get new start values.
    pub fn change(&mut self, id: &str, value: impl Into<Value>, ball_radius: f32) {
        self.set(id, value);
        self.renew(id, ball_radius);
    }

    /// Gives new start values to the settings that follow this one, which has just changed. Also
    /// for [`BALL_RADIUS`](crate::BALL_RADIUS).
    pub fn renew(&mut self, changed: &str, ball_radius: f32) {
        for (index, setting) in self.style.settings.iter().enumerate() {
            if setting.follows.contains(&changed) {
                self.values[index] = self.start_value(setting, ball_radius);
            }
        }
    }

    /// The user chooses another style. Values of settings that mean the same there are kept: those
    /// with the same id and start value that follow nothing. All others get their start values.
    pub fn change_style(&mut self, style: &'static Style, ball_radius: f32) {
        let starts = Self::new(self.style, ball_radius);
        let old = std::mem::replace(self, Self::new(style, ball_radius));
        for (index, setting) in style.settings.iter().enumerate() {
            if setting.follows.is_empty()
                && starts.get(setting.id) == Some(self.values[index])
                && let Some(value) = old.get(setting.id)
            {
                self.values[index] = value;
            }
        }
    }

    /// Start value of a setting next to the other values.
    pub fn start_value(&self, setting: &Setting, ball_radius: f32) -> Value {
        let value = (setting.default)(&self.situation(ball_radius));
        match (&setting.kind, value) {
            // An unusable ball radius must not cause a second problem. Also replaces NaN.
            (Kind::Number(range, _), Value::Number(value)) => {
                Value::Number(value.max(*range.start()).min(*range.end()))
            }
            _ => value,
        }
    }

    /// Whether a setting changes anything at the moment.
    pub fn uses(&self, setting: &Setting, ball_radius: f32) -> bool {
        (setting.used)(&self.situation(ball_radius))
    }

    /// Upper end where other settings limit a number further than its [`Kind`].
    pub fn most(&self, setting: &Setting, ball_radius: f32) -> Option<Most> {
        setting.most.map(|most| most(&self.situation(ball_radius)))
    }

    /// What a number accepts at the moment, for example for a slider. `None` for other kinds.
    pub fn number_range(&self, setting: &Setting, ball_radius: f32) -> Option<RangeInclusive<f32>> {
        let Kind::Number(range, _) = &setting.kind else {
            return None;
        };
        let (start, end) = (*range.start(), *range.end());
        let most = self.most(setting, ball_radius);
        Some(start..=most.map_or(end, |most| most.value.min(end).max(start)))
    }

    /// Share of the circle that takes room from the balls, 0.0..1.0. Useless if a setting is
    /// outside of its range.
    pub fn covered(&self, ball_radius: f32) -> f64 {
        (self.style.covered)(&self.situation(ball_radius))
    }

    /// Needs valid values.
    pub fn motion(&self, ball_radius: f32) -> Box<dyn Motion> {
        (self.style.motion)(&self.situation(ball_radius))
    }

    /// The start values for every combination of choices that a style offers. Whoever tests
    /// something for all of these also tests every style that is added later.
    pub fn variants(style: &'static Style, ball_radius: f32) -> Vec<Self> {
        let mut variants = vec![Self::new(style, ball_radius)];
        for setting in style.settings {
            if let Kind::Choice(choices) = setting.kind {
                variants = variants
                    .iter()
                    .flat_map(|variant| {
                        choices.iter().map(|choice| {
                            let mut variant = variant.clone();
                            variant.change(setting.id, choice.id, ball_radius);
                            variant
                        })
                    })
                    .collect();
            }
        }
        variants
    }

    fn situation(&self, ball_radius: f32) -> Situation<'_> {
        Situation {
            ball_radius,
            arms: self,
        }
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.style.settings.iter().position(|s| s.id == id)
    }
}
