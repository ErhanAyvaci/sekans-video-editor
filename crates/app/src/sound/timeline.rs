//! Sound of the editor: the mixer of the finished video, heard together with the picture.
//!
//! The sound is finished, so unlike in the other preview it sets the pace: the clock of the
//! picture is moved until both fit. Without speakers the clock runs alone.

use std::{sync::mpsc::Sender, thread::JoinHandle, time::Instant};

use sekans_audio::SAMPLE_RATE;

pub use super::feeder::{Part, Piece};
use super::{
    aim::Aim,
    engine::{Gone, Order as EngineOrder},
    feeder::{self, Order, Stream, stream},
    outlet::Outlet,
};
use crate::{editor::Playback, threads::wait_for, trial};

/// Seconds from the start of a sound until it is heard, as long as nothing was measured.
const USUAL_DELAY: f64 = 0.04;
const LONGEST_DELAY: f64 = 1.0;
/// When the sound is this many seconds behind, it starts again. Less is made up for by the
/// picture, which stands still for so long.
const TOO_LATE: f64 = 0.2;

pub struct TimelineSound {
    epoch: Instant,
    outlet: Outlet<Stream>,
    /// `None` when nothing will ever be heard.
    feeder: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
    /// What the feeder knows.
    parts: Vec<Part>,
    length: u64,
    /// Number of jumps of the playback when the stream was started that plays now.
    begun: Option<u64>,
    /// Number of the last start.
    number: u32,
    /// The stream was not heard yet.
    is_new: bool,
    delay: f64,
    aim: Aim,
}

impl TimelineSound {
    /// `wake` is called when speakers appear or disappear.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let epoch = Instant::now();
        let outlet = Outlet::start(trial::is_silent(), epoch, wake);
        let started = if outlet.is_closed() {
            None
        } else {
            feeder::start()
        };
        let (feeder, thread) = started.unzip();
        Self {
            thread,
            ..Self::with(epoch, outlet, feeder)
        }
    }

    /// Ends all threads. Nothing is heard any more.
    pub fn finish(&mut self) {
        self.outlet = Outlet::with(None);
        self.feeder = None;
        wait_for(self.thread.take());
    }

    #[cfg(test)]
    pub fn silent() -> Self {
        Self::with(Instant::now(), Outlet::with(None), None)
    }

    fn with(epoch: Instant, outlet: Outlet<Stream>, feeder: Option<Sender<Order>>) -> Self {
        Self {
            epoch,
            outlet,
            feeder,
            thread: None,
            parts: Vec::new(),
            length: 0,
            begun: None,
            number: 0,
            is_new: false,
            delay: USUAL_DELAY,
            aim: Aim::for_picture(),
        }
    }

    /// Whether there is any use in calling [`set`](Self::set).
    pub fn is_possible(&self) -> bool {
        self.feeder.is_some()
    }

    /// Everything that is heard, and the length of the timeline in samples. What plays goes on
    /// with it.
    pub fn set(&mut self, parts: Vec<Part>, length: u64) {
        let is_same = |(new, old): (&Part, &Part)| {
            let volume = old.volume;
            Part {
                volume,
                ..new.clone()
            } == *old
        };
        let only_volumes = self.length == length
            && self.parts.len() == parts.len()
            && parts.iter().zip(&self.parts).all(is_same);
        if only_volumes {
            for (index, (new, old)) in parts.iter().zip(&self.parts).enumerate() {
                if new.volume != old.volume {
                    self.tell(Order::Volume(index, new.volume));
                }
            }
        } else {
            self.tell(Order::Mix(parts.clone(), length));
        }
        (self.parts, self.length) = (parts, length);
    }

    fn tell(&self, order: Order) {
        if let Some(feeder) = &self.feeder {
            // Without the mixing thread there is silence.
            let _ = feeder.send(order);
        }
    }

    /// Call it with every picture and whenever the playback was changed.
    pub fn update(&mut self, playback: &mut Playback) {
        self.update_at(self.epoch.elapsed().as_secs_f64(), playback);
    }

    fn update_at(&mut self, now: f64, playback: &mut Playback) {
        if self.outlet.refresh() {
            self.lose();
        }
        self.outlet.want(playback.is_playing());
        if self.speak(now, playback).is_err() {
            self.outlet.disconnect();
            self.lose();
        }
    }

    /// Nobody listens any more, so the mixing thread has nothing to do until it plays again.
    fn lose(&mut self) {
        if self.begun.take().is_some() {
            self.tell(Order::Rest);
        }
    }

    fn speak(&mut self, now: f64, playback: &mut Playback) -> Result<(), Gone> {
        let Some(link) = self.outlet.link() else {
            return Ok(());
        };
        link.clean();
        if !playback.is_playing() {
            if self.begun.is_some() && link.send(EngineOrder::Pause)? {
                self.begun = None;
                self.tell(Order::Rest);
            }
            return Ok(());
        }
        if self.begun != Some(playback.jumps()) {
            let start = (playback.time() + self.delay).max(0.0) * f64::from(SAMPLE_RATE);
            let (stream, supply) = stream(start.round() as u64);
            let number = self.number.wrapping_add(1);
            if link.send(EngineOrder::Start(Box::new(stream), number))? {
                self.number = number;
                self.begun = Some(playback.jumps());
                self.is_new = true;
                self.aim = Aim::for_picture();
                self.tell(Order::Play(supply));
            }
            return Ok(());
        }
        if let Some(zero) = link.zero(self.number) {
            self.aim.measure(now, playback.time(), zero);
            let lead = self.aim.lead();
            if std::mem::take(&mut self.is_new) {
                self.delay = (self.delay - lead).clamp(0.0, LONGEST_DELAY);
            }
            if lead < -TOO_LATE {
                // The next picture starts it again.
                self.lose();
            } else if lead != 0.0 {
                playback.shift(lead);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::{
        Arc,
        mpsc::{self, Receiver},
    };

    use super::{
        super::{
            device::{Command, Device, Report},
            engine::{self, Engine},
            feeder::Feeder,
            tape::tests::tape,
        },
        *,
    };
    use crate::settings::store::tests::TestFolder;

    const PICTURE: f64 = 1.0 / 60.0;
    const BLOCK: f64 = 0.01;
    /// A beep starts every half second and lasts this many samples.
    const BEEP: usize = 2_400;
    const LENGTH: u64 = 40 * 48_000;
    const DURATION: u64 = 40 * 60;

    /// Pretended speakers and an interface that draws 60 pictures per second.
    struct Room {
        sound: TimelineSound,
        reports: Sender<Report<Stream>>,
        commands: Receiver<Command>,
        orders: Receiver<Order>,
        feeder: Feeder,
        engine: Option<Engine<Stream>>,
        playback: Playback,
        now: f64,
        next_picture: f64,
        /// How long the speakers keep a block before it is heard.
        delay: f64,
        /// Real seconds per second of the sound card.
        drift: f64,
        /// Second and frame of every picture.
        seen: Vec<(f64, u64)>,
        /// Second and value of every sample.
        heard: Vec<(f64, f32)>,
        folder: TestFolder,
    }

    impl Room {
        fn new() -> Self {
            let (device, reports, commands) = Device::fake();
            let (feeder, orders) = mpsc::channel();
            let outlet = Outlet::with(Some(device));
            let mut room = Self {
                sound: TimelineSound::with(Instant::now(), outlet, Some(feeder)),
                reports,
                commands,
                orders,
                feeder: Feeder::default(),
                engine: None,
                playback: Playback::default(),
                now: 50.0,
                next_picture: 50.0,
                delay: 0.03,
                drift: 1.0,
                seen: Vec::new(),
                heard: Vec::new(),
                folder: TestFolder::new(),
            };
            let beeps = |n: usize| if n % 24_000 < BEEP { 0.5 } else { 0.0 };
            let beeps = tape(&room.folder, LENGTH as usize, beeps);
            room.sound
                .set(vec![part(Piece::Tape(Arc::new(beeps), 0))], LENGTH);
            room
        }

        fn plug_in(&mut self) {
            let (link, engine) = engine::connect();
            self.engine = Some(engine);
            self.reports.send(Report::Connected(link)).unwrap();
        }

        fn run(&mut self, seconds: f64) {
            let end = self.now + seconds;
            while self.now < end {
                if self.now >= self.next_picture {
                    self.playback.update(self.now, DURATION);
                    self.sound.update_at(self.now, &mut self.playback);
                    self.seen.push((self.now, self.playback.frame()));
                    self.next_picture += PICTURE;
                }
                for order in self.orders.try_iter() {
                    self.feeder.obey(order);
                }
                while self.feeder.feed() {}
                if let Some(engine) = &mut self.engine {
                    let mut block = [0.0; 960];
                    engine.fill(&mut block, self.now + self.delay);
                    let samples = block
                        .chunks(2)
                        .enumerate()
                        .map(|(n, frame)| (self.now + self.delay + n as f64 / 48_000.0, frame[0]));
                    self.heard.extend(samples);
                }
                self.now += BLOCK * self.drift;
            }
        }

        /// Largest distance in frames between a beep and the picture that belongs to it.
        fn distance(&self, from: f64) -> f64 {
            let mut worst: f64 = 0.0;
            let mut count = 0;
            for (n, &(second, value)) in self.heard.iter().enumerate().skip(480) {
                let is_start =
                    value > 0.25 && self.heard[n - 480..n].iter().all(|(_, v)| *v < 0.25);
                if !is_start || second < from || second > self.now - 0.1 {
                    continue;
                }
                let seen = self.seen.iter().rfind(|(at, _)| *at <= second).unwrap();
                // Beeps begin every 30 frames.
                let frame = seen.1 as f64 + (second - seen.0) * 60.0;
                let off = (frame + 15.0).rem_euclid(30.0) - 15.0;
                worst = worst.max(off.abs());
                count += 1;
            }
            assert!(count >= 3, "only {count} beeps");
            worst
        }

        fn loudest_since(&self, second: f64) -> f32 {
            let late = self.heard.iter().filter(|(at, _)| *at >= second);
            late.fold(0.0, |most, (_, value)| most.max(value.abs()))
        }
    }

    fn part(piece: Piece) -> Part {
        Part {
            start: 0,
            length: LENGTH,
            volume: 1.0,
            fade_in: 0,
            fade_out: 0,
            continues: None,
            piece,
        }
    }

    #[test]
    fn picture_and_sound_stay_together_within_a_frame() {
        for (delay, drift) in [(0.03, 1.0), (0.12, 1.001), (0.01, 0.999)] {
            let mut room = Room::new();
            (room.delay, room.drift) = (delay, drift);
            room.plug_in();
            room.playback.toggle(DURATION);
            room.run(12.0);
            let from = 50.0 + 0.5;
            let distance = room.distance(from);
            assert!(distance <= 1.0, "{delay} {drift}: {distance}");
        }
    }

    #[test]
    fn a_jump_takes_the_sound_along() {
        let mut room = Room::new();
        room.plug_in();
        room.playback.toggle(DURATION);
        for frame in [900, 200, 1500] {
            room.run(0.7);
            room.playback.seek(frame);
            let jumped = room.now;
            room.run(2.5);
            assert!(room.distance(jumped + 0.2) <= 1.0, "{frame}");
            assert!(room.playback.frame().abs_diff(frame + 150) <= 5);
        }
    }

    #[test]
    fn a_pause_is_silent_and_speakers_are_only_open_while_it_plays() {
        let mut room = Room::new();
        room.plug_in();
        room.playback.toggle(DURATION);
        room.run(1.02);
        room.playback.pause();
        let paused = room.now;
        room.run(1.0);
        assert!(room.loudest_since(paused + 0.08) < 1e-6);
        room.playback.toggle(DURATION);
        let resumed = room.now;
        room.run(3.0);
        assert!(room.distance(resumed + 0.2) <= 1.0);
        let wanted = room.commands.try_iter().map(|command| match command {
            Command::Want(wanted) => wanted,
            _ => panic!(),
        });
        assert_eq!(wanted.collect::<Vec<_>>(), [true, false, true]);
    }

    #[test]
    fn without_speakers_the_clock_runs_alone_and_new_ones_join_in() {
        let mut room = Room::new();
        room.playback.toggle(DURATION);
        room.run(2.0);
        assert!(room.playback.frame().abs_diff(120) <= 2);
        room.plug_in();
        let joined = room.now;
        room.run(3.0);
        assert!(room.distance(joined + 0.3) <= 1.0);
        assert!(room.playback.frame().abs_diff(300) <= 5);
        // Pulled out again.
        room.engine = None;
        room.run(2.0);
        assert!(room.playback.frame().abs_diff(420) <= 5);
    }

    #[test]
    fn the_mixer_rests_when_the_speakers_are_pulled_out() {
        for is_paused in [false, true] {
            let mut room = Room::new();
            room.plug_in();
            room.playback.toggle(DURATION);
            room.run(1.0);
            room.engine = None;
            if is_paused {
                room.playback.pause();
            } else {
                room.playback.seek(600);
            }
            room.sound.update_at(room.now, &mut room.playback);
            let orders: Vec<_> = room.orders.try_iter().collect();
            assert!(matches!(orders[..], [Order::Rest]), "{is_paused}");
        }
    }

    #[test]
    fn only_what_changed_is_told_to_the_mixer() {
        let mut room = Room::new();
        room.run(0.1);
        let mut parts = room.sound.parts.clone();
        room.sound.set(parts.clone(), LENGTH);
        assert!(room.orders.try_recv().is_err());
        parts[0].volume = 0.3;
        room.sound.set(parts.clone(), LENGTH);
        assert!(matches!(room.orders.try_recv(), Ok(Order::Volume(0, 0.3))));
        parts[0].start = 800;
        room.sound.set(parts, LENGTH);
        assert!(matches!(room.orders.try_recv(), Ok(Order::Mix(..))));
        assert!(room.orders.try_recv().is_err());
    }
}
