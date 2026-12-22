//! From the events of a simulation to the finished sound.

mod support;

use std::fs;

use sekans_audio::{Cue, Frame, MAX_VOICES, Player, SAMPLE_RATE, Score, Sound, mix, write_wav};
use sekans_config::{SoundConfig, Timbre};
use sekans_sim::{
    EventKind, FRAMES_PER_SECOND, GameMode, RunStatus, SimEvent, Simulation, Snapshot, Speed,
    StepRate, TimedEvent,
};
use support::{Rehearsal, db, flood, part, play, rms, sound};

const RATE: f64 = SAMPLE_RATE as f64;
const VIDEO_FRAME: usize = (SAMPLE_RATE / FRAMES_PER_SECOND) as usize;
/// Highest value the limiter lets through.
const CEILING: f32 = 0.8;

#[test]
fn the_densest_flood_never_clips_and_stays_equally_loud() {
    let score = flood();
    std::thread::scope(|scope| {
        for timbre in Timbre::ALL {
            let score = &score;
            scope.spawn(move || {
                let sound = play(timbre, score);
                let peak = sound.as_flattened().iter().fold(0.0, |a: f32, b| {
                    assert!(b.is_finite());
                    a.max(b.abs())
                });
                assert!(peak <= CEILING, "{timbre:?}: {peak}");

                // The volume must not creep up while the notes get higher and overlap.
                let seconds: Vec<f64> = (1..44)
                    .map(|s| rms(part(&sound, f64::from(s), f64::from(s + 1))))
                    .collect();
                let loudest = seconds.iter().copied().fold(0.0, f64::max);
                let quietest = seconds.iter().copied().fold(1.0, f64::min);
                println!(
                    "{timbre:?}: peak {:.2} dBFS, {:.1} to {:.1} dBFS",
                    db(peak.into()),
                    db(quietest),
                    db(loudest)
                );
                assert!(db(loudest / quietest) < 8.0, "{timbre:?}");
                assert!(db(loudest) < -10.0, "{timbre:?}");
            });
        }
    });
}

/// A game with a few hits at known steps, an ending in slow motion and nothing random.
struct Sparse {
    rate: StepRate,
    tick: u64,
    finale_frames: u32,
}

impl Sparse {
    /// Simulated seconds of the hits. The finale starts at 2.0, so the last three are played in
    /// slow motion, up to 0.8 video seconds into it.
    const HITS: [f64; 7] = [0.25, 0.7375, 1.2125, 1.6, 2.05, 2.125, 2.2];
    const FINALE: f64 = 2.0;

    fn is_now(&self, seconds: f64) -> bool {
        (seconds * f64::from(self.rate.hz())).round() as u64 == self.tick
    }
}

impl GameMode for Sparse {
    fn step_rate(&self) -> StepRate {
        self.rate
    }

    fn begin_frame(&mut self) -> Speed {
        if self.status() == RunStatus::Running {
            return Speed::Normal;
        }
        self.finale_frames += 1;
        if self.finale_frames <= 60 {
            Speed::SlowMotion
        } else {
            Speed::Normal
        }
    }

    fn step(&mut self, events: &mut Vec<SimEvent>) {
        self.tick += 1;
        let mut add = |kind| {
            events.push(SimEvent {
                tick: self.tick,
                kind,
                position: [540.0, 1200.0],
                intensity: 0.5,
                count: 1,
            });
        };
        if Self::HITS.iter().any(|&time| self.is_now(time)) {
            add(EventKind::WallHit);
            add(EventKind::Spawn);
        }
        if self.is_now(Self::FINALE) {
            add(EventKind::Goal);
            add(EventKind::Finale);
        }
        if self.finale_frames == 61
            && self.tick % u64::from(self.rate.steps_per_frame(Speed::Normal)) == 1
        {
            add(EventKind::Burst);
        }
    }

    fn snapshot(&self, _: &mut Snapshot) {}

    fn status(&self) -> RunStatus {
        let start = (Self::FINALE * f64::from(self.rate.hz())).round() as u64;
        if self.tick < start {
            RunStatus::Running
        } else if self.finale_frames < 180 {
            RunStatus::Finale { tick: start }
        } else {
            RunStatus::Finished
        }
    }
}

fn run(mode: impl GameMode + 'static) -> (Vec<TimedEvent>, f64) {
    let mut simulation = Simulation::new(Box::new(mode));
    let mut events = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    (events, simulation.video_time())
}

/// Every event must be heard within one video frame of its time, also in slow motion.
#[test]
fn hits_are_heard_when_they_are_seen() {
    for rate in StepRate::ALL {
        let (events, duration) = run(Sparse {
            rate,
            tick: 0,
            finale_frames: 0,
        });
        let mut times: Vec<f64> = events.iter().map(|event| event.video_time).collect();
        times.dedup();
        assert_eq!(times.len(), Sparse::HITS.len() + 2, "{rate:?}");
        // 0.2 simulated seconds after the start of the finale are 0.8 seconds of video.
        assert!(times.iter().any(|time| (time - 2.8).abs() < 1e-9));

        // What a moment adds to the sound begins where the sounds with and without it part.
        let until = |time: f64| -> Vec<Frame> {
            let known = events.partition_point(|event| event.video_time <= time);
            play(
                Timbre::Marimba,
                &Score::from_events(&events[..known], duration),
            )
        };
        let mut before = until(0.0);
        for time in times {
            let after = until(time);
            let start = before
                .iter()
                .zip(&after)
                .position(|(a, b)| (a[0] - b[0]).abs() > 2e-3)
                .unwrap();
            let error = start as f64 / RATE - time;
            println!("{rate:?}: {time:.4} s, off by {:.2} ms", error * 1000.0);
            assert!(error.abs() < 1.0 / 60.0, "{time} s is off by {error} s");
            before = after;
        }
    }
}

#[test]
fn the_wav_file_is_exactly_as_long_as_the_video() {
    let folder = std::env::temp_dir().join(format!("sekans-audio-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    for limit in [2.0, 2.33, 3.017] {
        let (events, duration) = Rehearsal::new(StepRate::Hz240, 1000, limit).run();
        let sound = play(Timbre::Kalimba, &Score::from_events(&events, duration));
        let frames = (duration * f64::from(FRAMES_PER_SECOND)).round() as usize;
        assert_eq!(sound.len(), frames * VIDEO_FRAME);
        let path = folder.join("test.wav");
        write_wav(&path, &sound).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            44 + 4 * sound.len() as u64
        );
    }
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_wav_file_holds_48_khz_stereo_with_left_first() {
    let folder = std::env::temp_dir().join(format!("sekans-wav-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("test.wav");
    write_wav(&path, &[[0.5, -0.25], [1.0, 0.0], [7.0, -7.0]]).unwrap();
    let wav = fs::read(&path).unwrap();
    fs::remove_dir_all(&folder).unwrap();

    let u16_at = |at: usize| u16::from_le_bytes([wav[at], wav[at + 1]]);
    let u32_at = |at: usize| u32::from(u16_at(at)) | u32::from(u16_at(at + 2)) << 16;
    assert_eq!((&wav[..4], &wav[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
    assert_eq!(u32_at(4) as usize, wav.len() - 8);
    assert_eq!(u32_at(16), 16, "length of the format");
    assert_eq!(u16_at(20), 1, "PCM");
    assert_eq!(u16_at(22), 2, "channels");
    assert_eq!(u32_at(24), 48_000, "samples per second");
    assert_eq!(u32_at(28), 48_000 * 4, "bytes per second");
    assert_eq!(u16_at(32), 4, "bytes per frame");
    assert_eq!(u16_at(34), 16, "bits per sample");
    assert_eq!(&wav[36..40], b"data");
    assert_eq!(u32_at(40), 12);
    let samples: Vec<i16> = (44..wav.len())
        .step_by(2)
        .map(|at| u16_at(at) as i16)
        .collect();
    // Too loud is cut off instead of wrapping around.
    assert_eq!(samples, [16384, -8192, 32767, 0, 32767, -32767]);
}

/// Plays a run the way the preview does: one video frame of events, then its sound.
fn play_live(config: &SoundConfig, mode: Rehearsal) -> Vec<Frame> {
    let mut simulation = Simulation::new(Box::new(mode));
    let mut player = Player::new(config);
    let mut events = Vec::new();
    let mut sound = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
        events.drain(..).for_each(|event| player.push(&event));
        for _ in 0..VIDEO_FRAME {
            sound.push(player.next_frame());
            assert!(player.active_voices() <= MAX_VOICES);
        }
    }
    sound.extend((0..Player::LATENCY).map(|_| player.next_frame()));
    sound.split_off(Player::LATENCY)
}

#[test]
fn the_preview_sounds_exactly_like_the_video() {
    for (timbre, goal) in [(Timbre::NeonPluck, 30), (Timbre::Glass, 5000)] {
        let round = || Rehearsal::new(StepRate::Hz480, goal, 9.0);
        let (events, duration) = round().run();
        let reached = events.iter().any(|e| e.event.kind == EventKind::Goal);
        assert_eq!(reached, goal == 30);
        let config = SoundConfig {
            timbre,
            volume: 0.7,
            ..SoundConfig::default()
        };
        let video = mix(&config, &Score::from_events(&events, duration)).unwrap();
        let live = play_live(&config, round());
        assert_eq!(live.len(), video.len());
        let difference = live.iter().zip(&video).position(|(a, b)| a != b);
        assert_eq!(difference, None, "{timbre:?}");
        assert!(rms(&video) > 0.01);
    }
}

#[test]
fn a_milestone_is_heard_over_the_hit_that_reaches_it() {
    let event = |kind| TimedEvent {
        video_time: 0.5,
        event: SimEvent {
            tick: 120,
            kind,
            position: [540.0, 1200.0],
            intensity: 0.5,
            count: 10,
        },
    };
    let hit = [EventKind::WallHit, EventKind::Spawn].map(event);
    let milestone = [hit.as_slice(), &[event(EventKind::Milestone(10))]].concat();
    for timbre in Timbre::ALL {
        let [plain, marked] =
            [&hit[..], &milestone[..]].map(|e| play(timbre, &Score::from_events(e, 3.0)));
        assert!(rms(&plain) > 0.0);
        // Up to the hit nothing changes; then three notes sound instead of one.
        assert!(part(&plain, 0.0, 0.49) == part(&marked, 0.0, 0.49));
        let [one, three] = [&plain, &marked].map(|sound| rms(part(sound, 0.6, 1.5)));
        println!("{timbre:?}: {:.1} dB louder", db(three / one));
        assert!(three > one * 1.4, "{timbre:?}: {one} {three}");
    }
}

#[test]
fn the_ending_tells_success_from_running_out_of_time() {
    let with = |sounds: &[Sound]| {
        let cues = sounds.iter().map(|&sound| Cue { time: 0.0, sound });
        let score = Score {
            cues: cues.collect(),
            duration: 3.0,
        };
        play(Timbre::NeonPluck, &score)
    };
    let success = with(&[Sound::Goal, Sound::Finale]);
    let time_up = with(&[Sound::Finale]);
    assert!(success != time_up);
    assert!(success == with(&[Sound::Finale, Sound::Goal]));
    assert!(rms(&time_up) < rms(&success));
    assert!(rms(&time_up) > 0.01);
    assert!(with(&[Sound::Burst]) != with(&[Sound::Goal, Sound::Burst]));
}

#[test]
fn volume_scales_the_sound() {
    let score = support::demo_score();
    let at = |volume| {
        let config = SoundConfig {
            volume,
            ..sound(Timbre::Marimba)
        };
        mix(&config, &score).unwrap()
    };
    let full = at(1.0);
    let half = at(0.5);
    assert!(full.iter().zip(&half).all(|(a, b)| a[0] * 0.5 == b[0]));
    assert!(at(0.0).iter().all(|frame| *frame == [0.0; 2]));
}
