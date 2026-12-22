//! The settings being edited, their problems and the way back.

use sekans_config::{Field, FieldError, ProjectConfig};

const HISTORY: usize = 200;

pub struct Session {
    config: ProjectConfig,
    errors: Vec<FieldError>,
    history: Vec<ProjectConfig>,
    /// Setting changed last: dragging a slider is one step back, not hundreds.
    last_edited: Option<Field>,
    revision: u64,
}

impl Session {
    pub fn new(config: ProjectConfig) -> Self {
        Self {
            errors: problems(&config),
            config,
            history: Vec::new(),
            last_edited: None,
            revision: 0,
        }
    }

    /// The settings as the user sees them. They may have [`errors`](Self::errors).
    pub fn config(&self) -> &ProjectConfig {
        &self.config
    }

    pub fn errors(&self) -> &[FieldError] {
        &self.errors
    }

    /// The settings if a game can be made of them.
    pub fn usable(&self) -> Option<&ProjectConfig> {
        self.errors.is_empty().then_some(&self.config)
    }

    /// Rises with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The user changed one setting.
    pub fn edit(&mut self, field: Field, config: ProjectConfig) {
        if config != self.config {
            if self.last_edited != Some(field) {
                self.remember();
            }
            self.set(config);
            self.last_edited = Some(field);
        }
    }

    /// A button changed any number of settings.
    pub fn replace(&mut self, config: ProjectConfig) {
        if config != self.config {
            self.remember();
            self.set(config);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(config) = self.history.pop() {
            self.set(config);
        }
    }

    fn remember(&mut self) {
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(self.config.clone());
    }

    fn set(&mut self, config: ProjectConfig) {
        self.errors = problems(&config);
        self.config = config;
        self.last_edited = None;
        self.revision += 1;
    }
}

fn problems(config: &ProjectConfig) -> Vec<FieldError> {
    config.validate().err().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{
        ball, ball_mut, fit,
        random::{Rng, shuffled},
    };

    fn with_radius(session: &Session, radius: f32) -> ProjectConfig {
        let mut config = session.config().clone();
        fit::resize(ball_mut(&mut config), radius);
        config
    }

    #[test]
    fn undo_returns_to_the_settings_before_shuffling() {
        let mut session = Session::new(ProjectConfig::default());
        assert!(!session.can_undo());
        let mut rng = Rng::new(5);
        for _ in 0..3 {
            session.replace(shuffled(session.config(), &mut rng));
        }
        for _ in 0..3 {
            session.undo();
        }
        assert_eq!(session.config(), &ProjectConfig::default());
        assert!(!session.can_undo());
        assert_eq!(session.revision(), 6);
        session.undo();
        assert_eq!(session.revision(), 6);
    }

    #[test]
    fn dragging_one_slider_is_a_single_step() {
        let mut session = Session::new(ProjectConfig::default());
        for tenth in 91..=95 {
            session.edit(
                Field::BallRadius,
                with_radius(&session, tenth as f32 / 10.0),
            );
        }
        let mut goal = session.config().clone();
        ball_mut(&mut goal).goal = 500;
        session.edit(Field::Goal, goal);
        session.edit(Field::BallRadius, with_radius(&session, 7.0));

        session.undo();
        assert_eq!(ball(session.config()).ball_radius, 9.5);
        session.undo();
        assert_eq!(ball(session.config()).goal, 1000);
        session.undo();
        assert_eq!(session.config(), &ProjectConfig::default());
    }

    #[test]
    fn errors_follow_the_settings_without_changing_them() {
        let mut session = Session::new(ProjectConfig::default());
        session.edit(Field::BallRadius, with_radius(&session, 18.0));
        assert_eq!(session.errors().len(), 1);
        assert_eq!(session.errors()[0].field, Field::MaxBalls);
        assert_eq!(ball(session.config()).goal, 1000);
        session.undo();
        assert_eq!(session.errors(), []);
    }

    #[test]
    fn old_steps_are_forgotten_and_equal_settings_are_no_step() {
        let mut session = Session::new(ProjectConfig::default());
        session.replace(ProjectConfig::default());
        assert!(!session.can_undo());
        for seed in 0..=2 * HISTORY as u64 {
            let mut config = session.config().clone();
            config.seed = 100 + seed;
            session.replace(config);
        }
        assert_eq!(session.history.len(), HISTORY);
    }
}
