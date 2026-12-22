//! Sound of the preview. The same synthesizer makes the sound of the video.
//!
//! The synthesizer runs on the clock of the sound card, the picture on that of the screen. The
//! events come from frames that are not shown yet, so each can be placed where it will be heard
//! together with its picture.

mod aim;
mod device;
mod engine;

use std::{collections::VecDeque, time::Instant};

use sekans_audio::{Cue, Player as Synth, Sound as Kind};
use sekans_config::SoundConfig;
use sekans_sim::TimedEvent;

use crate::trial;
use aim::Aim;
use device::{Device, Report, SystemSpeakers};
use engine::{Gone, Link, Order};

/// Seconds after which a note is too late to be played at all.
const TOO_LATE: f64 = 0.1;
/// The same for sounds that happen only once.
const FAR_TOO_LATE: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Playing,
    /// Silent, may go on.
    Held,
    /// The last frame is shown. What still sounds fades by itself.
    Ended,
}

pub struct Sound {
    epoch: Instant,
    /// `None` when not even its thread could be started, and in tests.
    device: Option<Device>,
    link: Option<Link>,
    is_missing: bool,
    is_on: bool,
    /// What the device was told last.
    is_wanted: bool,
    /// Whether the synthesizer over there belongs to this run.
    has_begun: bool,
    is_running: bool,
    /// Number of the last start.
    number: u32,
    config: SoundConfig,
    /// Not sent yet, in seconds of the video.
    cues: VecDeque<Cue>,
    aim: Aim,
}

impl Sound {
    /// `wake` is called when speakers appear or disappear.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        Self::start(trial::is_silent(), wake)
    }

    fn start(is_muted: bool, wake: impl Fn() + Send + 'static) -> Self {
        let epoch = Instant::now();
        if is_muted {
            return Self {
                is_missing: true,
                is_on: false,
                ..Self::with(epoch, None)
            };
        }
        let device = Device::start(SystemSpeakers { epoch }, wake).ok();
        Self {
            is_missing: device.is_none(),
            ..Self::with(epoch, device)
        }
    }

    /// For tests that are not about sound.
    #[cfg(test)]
    pub fn silent() -> Self {
        Self::with(Instant::now(), None)
    }

    fn with(epoch: Instant, device: Option<Device>) -> Self {
        Self {
            epoch,
            device,
            link: None,
            is_missing: false,
            is_on: true,
            is_wanted: false,
            has_begun: false,
            is_running: false,
            number: 0,
            config: SoundConfig::default(),
            cues: VecDeque::new(),
            aim: Aim::new(),
        }
    }

    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// Turns the preview's sound on or off. Has nothing to do with the volume of the video.
    pub fn turn(&mut self, on: bool) {
        self.is_on = on;
    }

    /// Whether it should be heard, but there is nothing to hear it with.
    pub fn is_missing(&self) -> bool {
        self.is_on && self.is_missing
    }

    /// A new run starts at second 0.
    pub fn begin(&mut self) {
        self.cues.clear();
        self.has_begun = false;
    }

    /// Events of a frame that will be shown soon.
    pub fn hear(&mut self, events: &[TimedEvent]) {
        self.cues.extend(events.iter().filter_map(Cue::from_event));
    }

    /// Call it with every picture and whenever something changed. `time` is the second of the
    /// video that is seen now.
    pub fn update(&mut self, mode: Mode, time: f64, config: &SoundConfig) {
        let now = self.epoch.elapsed().as_secs_f64();
        self.update_at(now, mode, time, config);
    }

    fn update_at(&mut self, now: f64, mode: Mode, time: f64, config: &SoundConfig) {
        self.take_reports();
        let is_wanted = self.is_on && mode == Mode::Playing;
        if let Some(device) = &self.device
            && is_wanted != self.is_wanted
        {
            device.want(is_wanted);
            self.is_wanted = is_wanted;
        }
        while let Some(cue) = self.cues.front()
            && time - cue.time > patience(cue)
        {
            self.cues.pop_front();
        }
        if self.speak(now, mode, time, config).is_err() {
            self.disconnect();
        }
    }

    fn take_reports(&mut self) {
        while let Some(report) = self.device.as_ref().and_then(Device::report) {
            self.disconnect();
            match report {
                Report::Connected(link) => {
                    self.link = Some(link);
                    self.is_missing = false;
                }
                Report::Closed => {}
                Report::Missing => self.is_missing = true,
            }
        }
    }

    fn disconnect(&mut self) {
        self.link = None;
        self.has_begun = false;
        self.is_running = false;
    }

    fn speak(&mut self, now: f64, mode: Mode, time: f64, config: &SoundConfig) -> Result<(), Gone> {
        let Some(link) = &mut self.link else {
            return Ok(());
        };
        link.clean();
        let ends = mode == Mode::Ended && self.has_begun;
        if !(self.is_on && (mode == Mode::Playing || ends)) {
            if self.is_running && link.send(Order::Pause)? {
                self.is_running = false;
            }
            if !self.is_on {
                // Turned on again, it must not finish the notes from before.
                self.has_begun = false;
            }
            return Ok(());
        }

        if !(self.has_begun && self.is_running) {
            let number = self.number.wrapping_add(1);
            let order = if self.has_begun {
                Order::Play(number)
            } else {
                Order::Start(Box::new(Synth::new(config)), number)
            };
            if !link.send(order)? {
                return Ok(());
            }
            if !self.has_begun {
                self.config = config.clone();
            }
            (self.has_begun, self.is_running) = (true, true);
            self.number = number;
            self.aim = Aim::new();
        }
        if self.config != *config && link.send(Order::Sound(config.clone()))? {
            self.config = config.clone();
        }

        if mode == Mode::Playing
            && let Some(zero) = link.zero(self.number)
        {
            self.aim.measure(now, time, zero);
        }
        while link.has_room_for_cue()
            && let Some(cue) = self.cues.front()
            && let Some(place) = self.aim.place(cue.time)
        {
            link.send(Order::Cue(Cue {
                // What is due already is played at once.
                time: place.max(0.0),
                ..*cue
            }))?;
            self.cues.pop_front();
        }
        Ok(())
    }
}

fn patience(cue: &Cue) -> f64 {
    match cue.sound {
        Kind::Note(_) | Kind::Milestone { .. } => TOO_LATE,
        Kind::Goal | Kind::Finale | Kind::Burst => FAR_TOO_LATE,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender};

    use sekans_config::Timbre;
    use sekans_sim::{EventKind, FINALE_DURATION, SimEvent};

    use super::{device::Command, engine::Engine, *};

    /// Seconds between two pictures and between two blocks of the sound card.
    const PICTURE: f64 = 1.0 / 60.0;
    const BLOCK: f64 = 0.01;
    /// How long the pretended speakers keep a block before it is heard.
    const DELAY: f64 = 0.03;
    /// How far the events are ahead of the picture.
    const AHEAD: f64 = 0.13;

    #[test]
    fn it_can_be_muted_for_tests_and_only_on_request() {
        let mut muted = Sound::start(true, || {});
        assert!(!muted.is_on() && muted.device.is_none());
        // Not even the switch opens the speakers.
        muted.turn(true);
        muted.update(Mode::Playing, 0.0, &SoundConfig::default());
        assert!(muted.device.is_none() && muted.link.is_none());

        // The thread alone opens nothing before something is played.
        let usual = Sound::start(false, || {});
        assert!(usual.is_on() && usual.device.is_some() && !usual.is_wanted);
    }

    /// A sound card and a video in which a ball hits the wall twice per second.
    struct Stage {
        sound: Sound,
        reports: Sender<Report>,
        commands: Receiver<Command>,
        engine: Option<Engine>,
        config: SoundConfig,
        now: f64,
        next_picture: f64,
        /// Second of the video, and how fast it runs.
        time: f64,
        speed: f64,
        sent: f64,
        mode: Mode,
        /// Everything heard so far: its second, and how loud the block was.
        heard: Vec<(f64, f32)>,
        /// Seconds at which the picture showed a hit.
        seen: Vec<f64>,
    }

    fn event(kind: EventKind, time: f64) -> TimedEvent {
        TimedEvent {
            video_time: time,
            event: SimEvent {
                tick: 0,
                kind,
                position: [540.0, 400.0],
                intensity: 1.0,
                count: 5,
            },
        }
    }

    impl Stage {
        fn new() -> Self {
            let (device, reports, commands) = Device::fake();
            let mut stage = Self {
                sound: Sound::with(Instant::now(), Some(device)),
                reports,
                commands,
                engine: None,
                config: SoundConfig::default(),
                now: 100.0,
                next_picture: 100.0,
                time: 0.0,
                speed: 1.0,
                sent: 0.0,
                mode: Mode::Playing,
                heard: Vec::new(),
                seen: Vec::new(),
            };
            stage.plug_in();
            stage
        }

        fn plug_in(&mut self) {
            let (link, engine) = engine::connect();
            self.engine = Some(engine);
            self.reports.send(Report::Connected(link)).unwrap();
        }

        fn restart(&mut self) {
            self.sound.begin();
            (self.time, self.sent) = (0.0, 0.0);
            self.mode = Mode::Playing;
        }

        /// Lets real time pass.
        fn run(&mut self, seconds: f64) {
            let end = self.now + seconds;
            while self.now < end {
                if self.now >= self.next_picture {
                    self.draw();
                    self.next_picture = self.now + PICTURE;
                }
                if let Some(engine) = &mut self.engine {
                    let mut block = [0.0; 960];
                    engine.fill(&mut block, self.now + DELAY);
                    let peaks = block.chunks(96).enumerate().map(|(n, part)| {
                        let peak = part.iter().fold(0.0_f32, |most, s| most.max(s.abs()));
                        (self.now + DELAY + n as f64 * 0.001, peak)
                    });
                    self.heard.extend(peaks);
                }
                self.now += BLOCK;
            }
        }

        fn draw(&mut self) {
            if self.mode == Mode::Playing {
                let before = self.time;
                self.time += PICTURE.max(BLOCK * 2.0) * self.speed;
                let hit = (self.time * 2.0).floor() / 2.0;
                if hit > before {
                    self.seen.push(self.now - (self.time - hit) / self.speed);
                }
                while self.sent + 0.5 <= self.time + AHEAD {
                    self.sent += 0.5;
                    self.sound.hear(&[event(EventKind::WallHit, self.sent)]);
                }
            }
            self.sound
                .update_at(self.now, self.mode, self.time, &self.config);
        }

        /// Seconds at which a note begins.
        fn notes(&self) -> Vec<f64> {
            /// Milliseconds in which a note gets loud. While a long one still rings, the next
            /// never doubles the sound from one millisecond to the next.
            const RISE: usize = 4;
            let mut notes: Vec<f64> = Vec::new();
            for (n, &(second, peak)) in self.heard.iter().enumerate().skip(RISE + 8) {
                let before = &self.heard[n - RISE - 8..n - RISE];
                let before = before.iter().map(|(_, peak)| *peak);
                let is_new = notes.last().is_none_or(|last| second - last > 0.2);
                if is_new && peak > 0.05 && peak > before.fold(0.0, f32::max) * 2.0 {
                    notes.push(second);
                }
            }
            notes
        }

        fn loudest_since(&self, second: f64) -> f32 {
            let late = self.heard.iter().filter(|(at, _)| *at >= second);
            late.fold(0.0, |most, (_, peak)| most.max(*peak))
        }

        /// Every hit is heard when it is seen.
        fn assert_together(&self, from: f64, tolerance: f64) {
            let notes = self.notes();
            let seen: Vec<_> = self.seen.iter().filter(|at| **at >= from).collect();
            assert!(seen.len() >= 3);
            for &&seen in &seen[..seen.len() - 1] {
                let distance = notes.iter().map(|note| (note - seen).abs());
                let distance = distance.fold(f64::MAX, f64::min);
                assert!(distance < tolerance, "{distance} at {seen}: {notes:?}");
            }
        }
    }

    #[test]
    fn hits_are_heard_when_they_are_seen() {
        let mut stage = Stage::new();
        stage.run(6.0);
        stage.assert_together(0.0, 0.015);
    }

    #[test]
    fn a_slow_preview_keeps_its_sound_together() {
        let mut stage = Stage::new();
        stage.speed = 0.6;
        stage.run(12.0);
        stage.assert_together(0.0, 0.04);
    }

    #[test]
    fn a_pause_is_silent_and_the_sound_goes_on_in_time() {
        let mut stage = Stage::new();
        stage.run(3.0);
        stage.mode = Mode::Held;
        let paused = stage.now;
        stage.run(2.0);
        assert!(stage.loudest_since(paused + 0.1) < 1e-6);
        stage.mode = Mode::Playing;
        let resumed = stage.now;
        stage.run(4.0);
        stage.assert_together(resumed, 0.015);
    }

    #[test]
    fn starting_over_forgets_the_old_run() {
        let mut stage = Stage::new();
        stage.run(2.2);
        // Hits that lie ahead must not be heard any more.
        stage.sound.hear(&[event(EventKind::Finale, 2.4)]);
        stage.mode = Mode::Held;
        stage.run(0.05);
        stage.restart();
        let restarted = stage.now;
        stage.run(0.3);
        assert!(stage.loudest_since(restarted + 0.08) < 1e-3);
        stage.run(4.0);
        stage.assert_together(restarted, 0.015);
    }

    #[test]
    fn it_can_be_turned_off_and_on() {
        let mut stage = Stage::new();
        stage.run(2.0);
        stage.sound.turn(false);
        let off = stage.now;
        stage.run(2.0);
        assert!(stage.loudest_since(off + 0.1) < 1e-6);
        stage.sound.turn(true);
        let on = stage.now;
        stage.run(4.0);
        stage.assert_together(on + 0.2, 0.015);
        let wanted = stage.commands.try_iter().map(|command| match command {
            Command::Want(wanted) => wanted,
            _ => panic!(),
        });
        assert_eq!(wanted.collect::<Vec<_>>(), [true, false, true]);
    }

    #[test]
    fn without_speakers_nothing_piles_up_and_new_ones_join_in_time() {
        let mut stage = Stage::new();
        stage.run(2.0);
        stage.engine = None;
        stage.run(1.0);
        assert!(stage.sound.link.is_none(), "noticed without a report");
        stage.reports.send(Report::Missing).unwrap();
        stage.run(20.0);
        assert!(stage.sound.is_missing());
        assert!(stage.sound.cues.len() < 5);
        stage.sound.turn(false);
        assert!(!stage.sound.is_missing(), "nobody misses it");
        stage.sound.turn(true);

        stage.plug_in();
        let joined = stage.now;
        stage.run(4.0);
        assert!(!stage.sound.is_missing());
        stage.assert_together(joined + 0.2, 0.015);
    }

    #[test]
    fn a_change_of_speed_disturbs_only_the_next_notes() {
        let mut stage = Stage::new();
        for speed in [1.0, 0.5, 1.0] {
            stage.speed = speed;
            let changed = stage.now;
            stage.run(6.0);
            stage.assert_together(changed + 1.5, 0.025);
        }
    }

    #[test]
    fn volume_and_timbre_change_while_it_plays() {
        let mut stage = Stage::new();
        stage.run(2.0);
        stage.config.volume = 0.0;
        stage.config.timbre = Timbre::Glass;
        let muted = stage.now;
        stage.run(1.5);
        assert!(stage.loudest_since(muted + 0.4) < 1e-3);
        stage.config.volume = 1.0;
        let loud = stage.now;
        stage.run(3.0);
        assert!(stage.sound.has_begun);
        stage.assert_together(loud + 0.2, 0.015);
        // Not one note more than hits, so none was only found by chance.
        let (from, to) = (loud + 0.2, stage.seen.last().unwrap() + 0.1);
        let count = |times: &[f64]| times.iter().filter(|at| (from..to).contains(*at)).count();
        assert_eq!(count(&stage.notes()), count(&stage.seen));
    }

    #[test]
    fn the_volume_is_heard_as_loud_as_it_is_set() {
        /// Loudness of a new run whose volume is `start` first and `end` later.
        fn loudness(start: f32, end: f32, timbre: Timbre) -> f32 {
            let mut stage = Stage::new();
            stage.config.timbre = timbre;
            stage.config.volume = start;
            stage.run(2.0);
            stage.config.volume = end;
            let changed = stage.now;
            stage.run(3.0);
            stage.loudest_since(changed + 0.5)
        }
        for timbre in [Timbre::Marimba, Timbre::Glass] {
            let full = loudness(1.0, 1.0, timbre);
            assert!(full > 0.3);
            for (start, end) in [(0.0, 1.0), (1.0, 0.5), (0.0, 0.1), (0.5, 0.0)] {
                let expected = full * end;
                let heard = loudness(start, end, timbre);
                assert!((heard - expected).abs() < 0.01, "{start} {end}: {heard}");
            }
        }
    }

    #[test]
    fn hits_can_be_turned_down_while_they_play() {
        let mut stage = Stage::new();
        stage.run(2.0);
        // The other levels leave hits alone.
        stage.config.milestone_volume = 0.0;
        stage.config.finale_volume = 0.0;
        let changed = stage.now;
        stage.run(1.5);
        assert!(stage.loudest_since(changed + 0.4) > 0.1);
        stage.config.hit_volume = 0.0;
        let muted = stage.now;
        stage.run(2.0);
        assert!(stage.loudest_since(muted + 1.0) < 1e-3);
        stage.config.hit_volume = 1.0;
        let loud = stage.now;
        stage.run(1.5);
        assert!(stage.loudest_since(loud + 0.4) > 0.1);
        assert!(stage.sound.has_begun);
    }

    #[test]
    fn the_ending_fades_after_the_last_picture() {
        let mut stage = Stage::new();
        stage.run(1.0);
        let start = stage.time + 0.1;
        stage.sound.hear(&[event(EventKind::Finale, start)]);
        stage.run(0.1 + f64::from(FINALE_DURATION));
        stage.mode = Mode::Ended;
        stage.sent = f64::MAX;
        stage.run(0.3);
        let end = stage.now;
        stage.run(1.0);
        assert!(stage.loudest_since(end) < 1e-3);
        let wanted = stage.commands.try_iter().last();
        assert!(matches!(wanted, Some(Command::Want(false))));
    }
}
