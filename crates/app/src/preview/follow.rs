//! Decides when changed settings reach the preview.

use sekans_config::{Look, ProjectConfig, SoundConfig, TextConfig};

use crate::settings::session::Session;

/// Seconds without a further change before the game starts over, or new texts are drawn. Both take
/// longer than a frame, and nobody needs them while a slider moves or a word is typed.
const PAUSE: f64 = 0.25;

pub struct Follow {
    revision: Option<u64>,
    wanted: ProjectConfig,
    is_valid: bool,
    game_changed: f64,
    texts_changed: f64,
    /// Settings of the game in the preview.
    game: Option<ProjectConfig>,
    texts: TextConfig,
}

impl Follow {
    pub fn new() -> Self {
        let config = ProjectConfig::default();
        Self {
            revision: None,
            is_valid: false,
            game_changed: f64::NEG_INFINITY,
            texts_changed: f64::NEG_INFINITY,
            game: None,
            texts: config.texts.clone(),
            wanted: config,
        }
    }

    /// Call it with the current settings before anything else in a frame.
    pub fn observe(&mut self, session: &Session, now: f64) {
        if self.revision == Some(session.revision()) {
            return;
        }
        let config = session.config();
        // The first settings are no change that could be followed by another one.
        if self.revision.is_some() {
            if !same_game(&self.wanted, config) {
                self.game_changed = now;
            }
            if self.wanted.texts != config.texts {
                self.texts_changed = now;
            }
        }
        self.revision = Some(session.revision());
        self.is_valid = session.errors().is_empty();
        self.wanted = config.clone();
    }

    /// The settings of a new game, once it is time for one.
    pub fn take_game(&mut self, now: f64) -> Option<ProjectConfig> {
        if !self.wants_game() || now - self.game_changed < PAUSE {
            return None;
        }
        self.game = Some(self.wanted.clone());
        self.game.clone()
    }

    /// Whether [`texts`](Self::texts) just changed.
    pub fn take_texts(&mut self, now: f64) -> bool {
        let take = self.wants_texts() && now - self.texts_changed >= PAUSE;
        if take {
            self.texts = self.wanted.texts.clone();
        }
        take
    }

    /// Settings of the game in the preview.
    pub fn game(&self) -> Option<&ProjectConfig> {
        self.game.as_ref()
    }

    pub fn texts(&self) -> &TextConfig {
        &self.texts
    }

    /// Costs nothing, so it follows at once.
    pub fn look(&self) -> Look {
        self.wanted.look
    }

    /// Follows at once too. Changing it does not disturb the notes.
    pub fn sound(&self) -> &SoundConfig {
        &self.wanted.sound
    }

    /// Whether problems keep the settings from being played.
    pub fn is_blocked(&self) -> bool {
        !self.is_valid
    }

    /// Seconds until something can be taken, if nothing else changes.
    pub fn wait(&self, now: f64) -> Option<f64> {
        let game = self.wants_game().then_some(self.game_changed);
        let texts = self.wants_texts().then_some(self.texts_changed);
        game.into_iter()
            .chain(texts)
            .map(|changed| (changed + PAUSE - now).max(0.0))
            .reduce(f64::min)
    }

    fn wants_game(&self) -> bool {
        self.is_valid
            && self
                .game
                .as_ref()
                .is_none_or(|game| !same_game(game, &self.wanted))
    }

    fn wants_texts(&self) -> bool {
        self.texts != self.wanted.texts
    }
}

/// Whether both give the same run. Look, texts and sound only change how it is presented.
fn same_game(a: &ProjectConfig, b: &ProjectConfig) -> bool {
    a.mode == b.mode && a.seed == b.seed
}

#[cfg(test)]
mod tests {
    use sekans_config::Field;

    use super::*;
    use crate::settings::{ball_mut, fit};

    fn change(session: &mut Session, change: impl FnOnce(&mut ProjectConfig)) {
        let mut config = session.config().clone();
        change(&mut config);
        session.edit(Field::Gravity, config);
    }

    fn started() -> (Session, Follow) {
        let session = Session::new(ProjectConfig::default());
        let mut follow = Follow::new();
        follow.observe(&session, 0.0);
        assert!(
            follow.take_game(0.0).is_some(),
            "the first game is not held back"
        );
        assert_eq!(follow.wait(0.0), None);
        (session, follow)
    }

    #[test]
    fn a_moving_slider_restarts_the_game_only_once() {
        let (mut session, mut follow) = started();
        let mut now = 1.0;
        for step in 0..100 {
            now += 0.016;
            change(&mut session, |c| ball_mut(c).gravity = 500.0 + step as f32);
            follow.observe(&session, now);
            assert_eq!(follow.take_game(now), None);
        }
        assert!((follow.wait(now).unwrap() - PAUSE).abs() < 1e-9);
        assert_eq!(
            follow.take_game(now + PAUSE).as_ref(),
            Some(session.config())
        );
        assert_eq!(follow.take_game(now + 9.0), None);
    }

    #[test]
    fn a_change_that_is_taken_back_restarts_nothing() {
        let (mut session, mut follow) = started();
        change(&mut session, |c| c.seed = 99);
        follow.observe(&session, 1.0);
        session.undo();
        follow.observe(&session, 1.1);
        assert_eq!(follow.wait(1.1), None);
        assert_eq!(follow.take_game(5.0), None);
    }

    #[test]
    fn look_texts_and_sound_do_not_restart_the_game() {
        let (mut session, mut follow) = started();
        change(&mut session, |c| {
            c.look = Look::Normal;
            c.texts.title = "Yeni".to_owned();
            c.sound.volume = 0.5;
            c.sound.finale_volume = 0.25;
        });
        follow.observe(&session, 1.0);
        assert_eq!(follow.look(), Look::Normal);
        let sound = follow.sound();
        assert_eq!((sound.volume, sound.finale_volume), (0.5, 0.25));
        assert!(!follow.take_texts(1.0));
        assert_ne!(follow.texts().title, "Yeni");
        assert!(follow.take_texts(1.0 + PAUSE));
        assert_eq!(follow.texts().title, "Yeni");
        assert!(!follow.take_texts(2.0));
        assert_eq!(follow.take_game(2.0), None);
    }

    #[test]
    fn problems_keep_the_last_game() {
        let (mut session, mut follow) = started();
        change(&mut session, |c| fit::resize(ball_mut(c), 18.0));
        follow.observe(&session, 1.0);
        assert!(follow.is_blocked());
        assert_eq!((follow.take_game(9.0), follow.wait(9.0)), (None, None));
        assert_eq!(follow.game(), Some(&ProjectConfig::default()));
        change(&mut session, |c| {
            ball_mut(c).goal = 200;
            ball_mut(c).max_balls = 200;
        });
        follow.observe(&session, 10.0);
        assert!(!follow.is_blocked());
        assert_eq!(follow.take_game(11.0).as_ref(), Some(session.config()));
    }
}
