use sekans_config::{SoundConfig, Timbre};

use crate::level::{Group, Levels};
use crate::limiter::Limiter;
use crate::reverb::Reverb;
use crate::scale::{MAX_STEP, pentatonic_hz};
use crate::timbre::recipe;
use crate::voice::{Strike, Voice, ramp};
use crate::{Frame, SAMPLE_RATE, samples};

/// Most notes that sound at the same time.
pub const MAX_VOICES: usize = 32;

/// Seconds over which strikes are counted to judge how busy it is.
const BUSY_SECONDS: f32 = 0.25;

/// A place for one voice, with the note that waits until the old one has faded out.
#[derive(Default)]
struct Slot {
    voice: Option<Voice>,
    waiting: Option<Voice>,
}

/// One note of a short melody: pitch relative to C4, start in seconds, pan.
type FigureNote = (f32, f32, f32);

/// How all notes of a short melody are played.
struct Figure {
    group: Group,
    velocity: f32,
    gain: f32,
    /// Seconds until the lowest partials have fallen by 60 dB, for every timbre.
    ring: f32,
}

/// Produces the sound one sample at a time.
///
/// The output is late by [`LATENCY`](crate::limiter::LATENCY) samples because the limiter looks
/// ahead. All numbers given to it must be finite.
pub(crate) struct Synth {
    timbre: Timbre,
    levels: Levels,
    slots: [Slot; MAX_VOICES],
    /// Notes that are still to come: samples to wait and strike.
    upcoming: Vec<(u64, Strike)>,
    reverb: Reverb,
    limiter: Limiter,
    /// Strikes per second, smoothed.
    rate: f32,
    strikes: u32,
    /// Samples left and total length of the final fade.
    fade: Option<(u64, u64)>,
}

impl Synth {
    /// Most notes that wait at the same time. More would not be heard anyway.
    const MOST_UPCOMING: usize = 64;

    pub fn new(config: &SoundConfig) -> Self {
        Self {
            timbre: config.timbre,
            levels: Levels::new(config),
            slots: std::array::from_fn(|_| Slot::default()),
            upcoming: Vec::with_capacity(Self::MOST_UPCOMING),
            reverb: Reverb::new(),
            limiter: Limiter::new(),
            rate: 0.0,
            strikes: 0,
            fade: None,
        }
    }

    /// Changes the timbre of the notes to come and the volume of each group of notes.
    pub fn set_sound(&mut self, config: &SoundConfig) {
        self.timbre = config.timbre;
        self.levels.set(config);
    }

    /// Strikes a note of the pentatonic scale.
    ///
    /// `velocity` is 0.0..=1.0; `pan` goes from -1.0 (left) to 1.0 (right). `gain` changes the
    /// volume but not the character. The note starts after `delay` samples.
    pub fn strike(&mut self, step: u32, velocity: f32, pan: f32, gain: f32, delay: u64) {
        // When strikes come fast, each is quieter and shorter. The total stays equally loud
        // and single notes stay audible instead of blurring into a hum.
        let busy = self.rate;
        self.rate += 1.0 / BUSY_SECONDS;
        let strike = Strike {
            group: Group::Hit,
            timbre: self.timbre,
            hz: pentatonic_hz(step),
            velocity,
            pan,
            gain: gain / (1.0 + busy / 10.0).sqrt(),
            length: 1.0 / (1.0 + busy / 25.0),
        };
        if delay == 0 {
            self.start(strike);
        } else if self.upcoming.len() < Self::MOST_UPCOMING {
            self.upcoming.push((delay, strike));
        }
    }

    /// Plays the ending: a rising chord for a reached goal, otherwise a soft falling one.
    pub fn finale(&mut self, goal: bool) {
        const REACHED: [FigureNote; 8] = [
            (0.5, 0.0, 0.0),
            (1.0, 0.0, -0.3),
            (1.5, 0.07, 0.3),
            (2.0, 0.14, -0.5),
            (2.52, 0.21, 0.5),
            (3.0, 0.28, -0.7),
            (4.0, 0.36, 0.7),
            (4.0, 0.62, 0.0),
        ];
        // A minor, which uses the same notes as the scale of the hits.
        const TIME_UP: [FigureNote; 6] = [
            (2.52, 0.0, 0.4),
            (2.0, 0.17, -0.4),
            (1.682, 0.35, 0.3),
            (1.26, 0.55, -0.3),
            (0.841, 0.80, 0.0),
            (0.42, 0.80, 0.0),
        ];
        if goal {
            let style = Figure {
                group: Group::Finale,
                velocity: 0.9,
                gain: 0.5,
                ring: 5.0,
            };
            self.play(&REACHED, &style);
        } else {
            let style = Figure {
                group: Group::Finale,
                velocity: 0.6,
                gain: 0.6,
                ring: 4.0,
            };
            self.play(&TIME_UP, &style);
        }
    }

    /// The balls fly apart: a low strike and, for a reached goal, a run that spreads upwards from
    /// the middle to both sides.
    pub fn burst(&mut self, goal: bool) {
        const LOW: [FigureNote; 2] = [(0.5, 0.0, -0.2), (0.75, 0.0, 0.2)];
        const RUN: [FigureNote; 9] = [
            (2.0, 0.000, 0.0),
            (2.245, 0.035, -0.2),
            (2.52, 0.070, 0.3),
            (3.0, 0.105, -0.4),
            (3.364, 0.140, 0.5),
            (4.0, 0.175, -0.6),
            (4.49, 0.210, 0.7),
            (5.04, 0.245, -0.8),
            (6.0, 0.280, 0.9),
        ];
        let low = Figure {
            group: Group::Finale,
            velocity: 0.9,
            gain: if goal { 0.8 } else { 0.5 },
            ring: 2.0,
        };
        self.play(&LOW, &low);
        if goal {
            let run = Figure {
                group: Group::Finale,
                velocity: 0.6,
                gain: 0.45,
                ring: 2.0,
            };
            self.play(&RUN, &run);
        }
    }

    /// Three quick notes that rise by an octave.
    pub fn milestone(&mut self, step: u32) {
        /// From here, the last note reaches the highest step.
        const HIGHEST: u32 = MAX_STEP - 5;
        let step = step.min(HIGHEST);
        let ratio = |above| pentatonic_hz(step + above) / pentatonic_hz(0);
        let notes = [
            (ratio(0), 0.0, -0.4),
            (ratio(2), 0.08, 0.4),
            (ratio(5), 0.16, 0.0),
        ];
        let style = Figure {
            group: Group::Milestone,
            velocity: 0.9,
            gain: 0.7,
            ring: 1.8,
        };
        self.play(&notes, &style);
    }

    fn play(&mut self, notes: &[FigureNote], style: &Figure) {
        let partials = recipe(self.timbre).partials.iter();
        let longest = partials.map(|partial| partial.t60).fold(0.1, f32::max);
        let free = Self::MOST_UPCOMING - self.upcoming.len();
        self.upcoming
            .extend(notes.iter().take(free).map(|&(ratio, delay, pan)| {
                let strike = Strike {
                    group: style.group,
                    timbre: self.timbre,
                    hz: pentatonic_hz(0) * ratio,
                    velocity: style.velocity,
                    pan,
                    gain: style.gain,
                    length: style.ring / longest,
                };
                (samples(delay.into()), strike)
            }));
    }

    /// Fades everything to silence. The synth stays silent afterwards.
    ///
    /// `length` is in samples. Once it has started, further calls change nothing.
    pub fn fade_out(&mut self, length: u64) {
        let length = length.max(1);
        self.fade.get_or_insert((length, length));
    }

    /// Number of notes that sound right now.
    pub fn active_voices(&self) -> usize {
        self.slots.iter().filter(|s| s.voice.is_some()).count()
    }

    /// Computes the next stereo sample.
    pub fn next_frame(&mut self) -> Frame {
        self.start_due_notes();
        self.rate *= 1.0 - 1.0 / (BUSY_SECONDS * SAMPLE_RATE as f32);

        // Muted notes keep their places, so that no volume changes which notes are heard.
        let volumes = self.levels.next();
        let mut dry = [0.0; 2];
        for slot in &mut self.slots {
            let Some(voice) = &mut slot.voice else {
                continue;
            };
            let volume = volumes[voice.group as usize];
            let [left, right] = voice.next();
            dry[0] += left * volume;
            dry[1] += right * volume;
            if voice.is_finished() {
                slot.voice = slot.waiting.take();
            }
        }

        let send = recipe(self.timbre).reverb;
        let wet = self.reverb.next(dry.map(|sample| sample * send));
        let mut out = [dry[0] + wet[0], dry[1] + wet[1]];
        if let Some((left, length)) = &mut self.fade {
            let gain = ramp(*left as f32 / *length as f32);
            out = out.map(|sample| sample * gain);
            *left = left.saturating_sub(1);
        }
        self.limiter.next(out)
    }

    fn start_due_notes(&mut self) {
        let mut index = 0;
        while index < self.upcoming.len() {
            if self.upcoming[index].0 == 0 {
                let (_, strike) = self.upcoming.remove(index);
                self.start(strike);
            } else {
                self.upcoming[index].0 -= 1;
                index += 1;
            }
        }
    }

    fn start(&mut self, strike: Strike) {
        let voice = Voice::new(strike, self.strikes);
        self.strikes = self.strikes.wrapping_add(1);
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.voice.is_none()) {
            slot.voice = Some(voice);
            return;
        }
        // All places are taken: the quietest note fades out within 4 ms and makes room.
        let quietest = self
            .slots
            .iter_mut()
            .filter_map(|slot| match &slot.voice {
                Some(old) if !old.is_releasing() => Some((old.level(), slot)),
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, slot)) = quietest {
            if let Some(old) = &mut slot.voice {
                old.release();
            }
            slot.waiting = Some(voice);
        }
        // Otherwise 32 notes started within 4 ms, and one more would not be heard.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(timbre: Timbre) -> Synth {
        Synth::new(&SoundConfig {
            timbre,
            ..SoundConfig::default()
        })
    }

    #[test]
    fn never_more_than_32_voices_and_new_notes_still_start() {
        let mut synth = synth(Timbre::Glass);
        let mut most = 0;
        for n in 0..200 {
            synth.strike(n % 13, 1.0, 0.0, 1.0, 0);
            for _ in 0..240 {
                synth.next_frame();
                most = most.max(synth.active_voices());
            }
        }
        assert_eq!(most, MAX_VOICES);
        assert_eq!(synth.strikes, 200);
        assert!(synth.slots.iter().all(|slot| slot.waiting.is_none()));
    }

    #[test]
    fn a_flood_in_one_instant_is_survived() {
        let mut synth = synth(Timbre::Marimba);
        for n in 0..500 {
            synth.strike(n % 13, 1.0, 0.0, 1.0, 0);
        }
        for _ in 0..2000 {
            synth.next_frame();
            assert!(synth.active_voices() <= MAX_VOICES);
        }
    }

    #[test]
    fn fades_to_exact_silence() {
        let mut synth = synth(Timbre::Glass);
        synth.strike(0, 1.0, 0.0, 1.0, 0);
        for _ in 0..4800 {
            synth.next_frame();
        }
        synth.fade_out(2400);
        for _ in 0..2400 + crate::limiter::LATENCY + 1 {
            synth.next_frame();
        }
        assert_eq!(synth.next_frame(), [0.0; 2]);
    }
}
