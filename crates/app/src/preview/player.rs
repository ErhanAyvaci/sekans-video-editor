//! The game in the preview: what is shown now and what the user does with it. Knows nothing about
//! windows and graphics.

use std::{collections::VecDeque, sync::Arc};

use sekans_render::Effects;
use sekans_sim::Snapshot;

use super::{
    clock::Clock,
    follow::Follow,
    run::{Frame, Next, Run},
};
use crate::{
    settings::session::Session,
    sound::{Mode, Sound},
};

/// Frames taken from the simulation before they are shown (133 ms). Their sounds need that time
/// to get through the synthesizer and the sound card.
const AHEAD: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Playing,
    Paused,
    /// The last frame stays on the screen.
    Finished,
    /// The simulation stopped by itself.
    Failed,
}

/// The frame on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub snapshot: Snapshot,
    /// Second of the video.
    pub video_time: f64,
}

pub struct Player {
    follow: Follow,
    clock: Clock,
    state: State,
    run: Option<Run>,
    /// Frames that come next.
    ahead: VecDeque<Box<Frame>>,
    /// Seed of a run whose first frame is not there yet. Until then the old frame stays.
    arriving: Option<u64>,
    shown: Option<Shown>,
    /// Particles of the shown frame.
    effects: Effects,
    redraw: bool,
    sound: Sound,
    /// Wakes the interface from another thread.
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Player {
    /// Starts to play as soon as it gets valid settings.
    pub fn new(sound: Sound, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            follow: Follow::new(),
            clock: Clock::new(),
            state: State::Playing,
            run: None,
            ahead: VecDeque::new(),
            arriving: None,
            shown: None,
            effects: Effects::new(0),
            redraw: false,
            sound,
            wake: Arc::new(wake),
        }
    }

    /// Follows the settings and moves on to the frame of this moment. Never waits. `now` is any
    /// clock in seconds.
    pub fn update(&mut self, session: &Session, now: f64) {
        let look = self.follow.look();
        self.follow.observe(session, now);
        self.redraw |= self.follow.look() != look;
        self.redraw |= self.follow.take_texts(now);
        if let Some(config) = self.follow.take_game(now) {
            if self.state != State::Paused {
                self.state = State::Playing;
            }
            self.start(config);
        }

        self.advance(now);
        self.look_ahead();
    }

    fn advance(&mut self, now: f64) {
        if self.run.is_none() {
            return;
        }
        if let Some(seed) = self.arriving {
            match self.next_frame() {
                Next::Frame(frame) => {
                    self.arriving = None;
                    self.effects.reset(seed);
                    self.clock = Clock::new();
                    self.clock.tick(now);
                    self.sound.begin();
                    self.show(*frame);
                }
                Next::NotYet => {}
                Next::Nothing => self.fail(),
            }
            return;
        }
        if self.state != State::Playing {
            return;
        }
        let due = self.clock.tick(now);
        for done in 0..due {
            if self.run.is_none() {
                return;
            }
            match self.next_frame() {
                // Every frame is taken in turn, only the drawing is left out.
                Next::Frame(frame) => self.show(*frame),
                Next::NotYet => {
                    self.clock.miss(due - done);
                    return;
                }
                Next::Nothing => self.fail(),
            }
        }
    }

    fn next_frame(&mut self) -> Next {
        self.look_ahead();
        if let Some(frame) = self.ahead.pop_front() {
            return Next::Frame(frame);
        }
        self.run.as_ref().map_or(Next::Nothing, Run::next)
    }

    /// Takes frames that are ready, for their sounds.
    fn look_ahead(&mut self) {
        if self.arriving.is_some() {
            return; // The sound of the old run is still there.
        }
        while self.ahead.len() < AHEAD
            && let Some(Next::Frame(frame)) = self.run.as_ref().map(Run::next)
        {
            self.sound.hear(&frame.events);
            self.ahead.push_back(frame);
        }
    }

    /// Brings the sound in line with the picture. Call it last in every frame, when all buttons
    /// had their effect.
    pub fn speak(&mut self) {
        let mode = match self.state {
            State::Playing if self.arriving.is_none() && self.run.is_some() => Mode::Playing,
            State::Finished => Mode::Ended,
            _ => Mode::Held,
        };
        let time = self.shown.as_ref().map_or(0.0, |shown| shown.video_time);
        let time = time + self.clock.rest();
        self.sound.update(mode, time, self.follow.sound());
    }

    pub fn sound(&mut self) -> &mut Sound {
        &mut self.sound
    }

    fn start(&mut self, config: sekans_config::ProjectConfig) {
        let wake = self.wake.clone();
        self.arriving = Some(config.seed);
        self.ahead.clear();
        match Run::start(config, move || wake()) {
            Ok(run) => self.run = Some(run),
            Err(_) => self.fail(),
        }
    }

    /// The simulation is gone. "Baştan" tries again.
    fn fail(&mut self) {
        self.run = None;
        self.ahead.clear();
        self.arriving = None;
        self.state = State::Failed;
    }

    fn show(&mut self, frame: Frame) {
        self.effects.advance(&frame.snapshot, &frame.events);
        self.shown = Some(Shown {
            snapshot: frame.snapshot,
            video_time: frame.video_time,
        });
        self.redraw = true;
        if frame.is_last {
            self.state = State::Finished;
            self.run = None;
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    pub fn effects(&self) -> &Effects {
        &self.effects
    }

    pub fn follow(&self) -> &Follow {
        &self.follow
    }

    /// Whether the picture changed since the last call.
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    /// Whether there is a game at all.
    pub fn can_play(&self) -> bool {
        self.follow.game().is_some()
    }

    pub fn is_behind(&self) -> bool {
        self.state == State::Playing && self.clock.is_behind()
    }

    /// Seconds until the next [`update`](Self::update) has something to do. `None`: only when the
    /// user or another thread does something.
    pub fn wait(&self, now: f64) -> Option<f64> {
        let moves = self.state == State::Playing && self.run.is_some() && self.arriving.is_none();
        if moves {
            Some(0.0)
        } else {
            self.follow.wait(now)
        }
    }

    pub fn pause(&mut self) {
        if self.state == State::Playing {
            self.state = State::Paused;
        }
    }

    /// Plays or pauses. A finished video starts over.
    pub fn toggle(&mut self) {
        match self.state {
            State::Playing => self.state = State::Paused,
            State::Paused if self.run.is_some() => {
                self.state = State::Playing;
                // The time spent pausing is not due.
                self.clock = Clock::new();
            }
            State::Paused | State::Finished | State::Failed => self.restart(),
        }
    }

    pub fn restart(&mut self) {
        if let Some(config) = self.follow.game().cloned() {
            self.state = State::Playing;
            self.start(config);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use sekans_config::{Field, Look, ProjectConfig};
    use sekans_sim::Simulation;

    use super::*;
    use crate::settings::ball_mut;

    /// A game that ends after a few seconds.
    fn short_game() -> ProjectConfig {
        let mut config = ProjectConfig::default();
        let ball = ball_mut(&mut config);
        ball.goal = 30;
        ball.max_balls = 30;
        ball.initial_balls = 10;
        ball.time_limit = 5.0;
        config
    }

    fn edit(session: &mut Session, change: impl FnOnce(&mut ProjectConfig)) {
        let mut config = session.config().clone();
        change(&mut config);
        session.edit(Field::Gravity, config);
    }

    /// Waits, in real time, until the first frame of a new run is there.
    fn arrive(player: &mut Player, session: &Session, now: f64) {
        for _ in 0..4000 {
            player.update(session, now);
            if player.arriving.is_none() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("no first frame");
    }

    /// Plays to the end, drawing `hz` times per second, and returns the shown frames.
    fn watch(session: &Session, hz: f64) -> Vec<(Shown, Effects)> {
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, session, 0.0);
        let mut now = 0.0;
        let mut drawn = Vec::new();
        loop {
            if player.take_redraw() {
                let shown = player.shown().unwrap().clone();
                drawn.push((shown, player.effects().clone()));
            }
            if player.state() == State::Finished {
                return drawn;
            }
            now += 1.0 / hz;
            // A slow test machine must not decide which frames are drawn.
            thread::sleep(Duration::from_micros(300));
            player.update(session, now);
        }
    }

    #[test]
    fn pausing_never_starts_it() {
        let session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, &session, 0.0);
        for _ in 0..2 {
            player.pause();
            assert_eq!(player.state(), State::Paused);
        }
        player.state = State::Finished;
        player.pause();
        assert_eq!(player.state(), State::Finished);
    }

    /// Every frame as the export draws it.
    fn reference(config: &ProjectConfig) -> Vec<(Shown, Effects)> {
        let mut simulation = Simulation::from_config(config).unwrap();
        let mut effects = Effects::new(config.seed);
        let mut events = Vec::new();
        let mut frames = Vec::new();
        while !simulation.is_finished() {
            let mut snapshot = Snapshot::default();
            simulation.snapshot(&mut snapshot);
            effects.advance(&snapshot, &events);
            events.clear();
            let video_time = simulation.video_time();
            let shown = Shown {
                snapshot,
                video_time,
            };
            frames.push((shown, effects.clone()));
            simulation.advance_frame(&mut events);
        }
        frames
    }

    #[test]
    fn skipped_drawings_change_nothing_in_the_game() {
        let session = Session::new(short_game());
        let all = reference(session.config());
        assert!(all.iter().any(|(_, effects)| effects.particle_count() > 0));
        for hz in [14.0, 60.0, 144.0] {
            let drawn = watch(&session, hz);
            for frame in &drawn {
                let number = (frame.0.video_time * 60.0).round() as usize;
                assert!(frame == &all[number], "{hz} Hz, frame {number}");
            }
            assert!(
                drawn.last() == all.last(),
                "{hz} Hz stops at the last frame"
            );
            assert!(drawn.first() == all.first());
            if hz < 20.0 {
                assert!(drawn.len() < all.len() / 3);
            }
        }
    }

    #[test]
    fn pausing_stops_time_and_all_work() {
        let session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, &session, 0.0);
        assert_eq!(player.wait(0.0), Some(0.0));
        player.toggle();
        assert_eq!((player.state(), player.wait(0.0)), (State::Paused, None));
        player.take_redraw();
        player.update(&session, 50.0);
        assert!(!player.take_redraw());
        assert_eq!(player.shown().unwrap().video_time, 0.0);
        player.toggle();
        player.update(&session, 100.0);
        assert_eq!(
            player.shown().unwrap().video_time,
            0.0,
            "nothing to catch up"
        );
    }

    #[test]
    fn a_new_game_replaces_the_old_one_without_a_gap() {
        let mut session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, &session, 0.0);
        edit(&mut session, |c| ball_mut(c).initial_balls = 3);
        player.update(&session, 0.01);
        player.toggle();
        assert!(player.wait(0.01).unwrap() > 0.2);
        assert_eq!(player.shown().unwrap().snapshot.balls.len(), 10);
        arrive(&mut player, &session, 1.0);
        assert_eq!(player.shown().unwrap().snapshot.balls.len(), 3);
        assert_eq!(player.state(), State::Paused, "stays as the user left it");
    }

    #[test]
    fn a_new_look_is_drawn_without_starting_over() {
        let mut session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, &session, 0.0);
        player.toggle();
        player.take_redraw();
        edit(&mut session, |c| c.look = Look::Normal);
        player.update(&session, 1.0);
        assert!(player.take_redraw() && player.arriving.is_none());
        assert_eq!(player.follow().look(), Look::Normal);
    }

    #[test]
    fn a_finished_video_stays_and_can_start_over() {
        let session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        arrive(&mut player, &session, 0.0);
        let mut now = 0.0;
        while player.state() != State::Finished {
            now += 0.05;
            thread::sleep(Duration::from_micros(300));
            player.update(&session, now);
        }
        assert!(player.shown().unwrap().snapshot.finale.is_some());
        assert_eq!(player.wait(now), None);
        player.toggle();
        assert_eq!(player.state(), State::Playing);
        arrive(&mut player, &session, now);
        assert_eq!(player.shown().unwrap().video_time, 0.0);
    }

    #[test]
    fn nothing_but_the_user_pauses() {
        let mut session = Session::new(short_game());
        let mut player = Player::new(Sound::silent(), || {});
        let mut now = 0.0;
        for step in 0..1500_u32 {
            // Smooth stretches, hiccups, and a window that was hidden for a while.
            now += match step % 200 {
                90 => 0.4,
                150 => 60.0,
                _ => 1.0 / 60.0,
            };
            match step % 350 {
                60 => edit(&mut session, |c| c.seed += 1),
                120 => edit(&mut session, |c| ball_mut(c).goal = 31),
                180 => session.undo(),
                240 => edit(&mut session, |c| c.sound.volume = 0.0),
                300 => session.replace(short_game()),
                _ => {}
            }
            player.update(&session, now);
            player.speak();
            assert_ne!(player.state(), State::Paused, "{step}");
            assert_ne!(player.state(), State::Failed, "{step}");
            // It goes on by itself, or tells that it waits for something.
            assert!(
                player.wait(now).is_some()
                    || player.arriving.is_some()
                    || player.state() == State::Finished,
                "{step}"
            );
            thread::sleep(Duration::from_micros(500));
        }
    }

    #[test]
    fn without_valid_settings_there_is_nothing_to_play() {
        let mut config = short_game();
        ball_mut(&mut config).goal = 31;
        let mut session = Session::new(config);
        let mut player = Player::new(Sound::silent(), || {});
        player.update(&session, 0.0);
        player.toggle();
        player.restart();
        assert!(!player.can_play() && player.shown().is_none());
        assert!(player.follow().is_blocked());
        session.replace(short_game());
        player.update(&session, 1.0);
        arrive(&mut player, &session, 2.0);
        assert!(player.shown().is_some());
    }
}
