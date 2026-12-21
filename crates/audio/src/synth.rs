use crate::limiter::Limiter;
use crate::reverb::Reverb;
use crate::scale::pentatonic_hz;
use crate::voice::{Strike, Voice, ramp};
use crate::{Frame, SAMPLE_RATE, Timbre, samples};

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

/// Produces the sound one sample at a time.
///
/// The output is late by [`Synth::LATENCY`] samples because the limiter looks ahead.
pub struct Synth {
    timbre: Timbre,
    slots: [Slot; MAX_VOICES],
    /// Notes of the final chord that are still to come: samples to wait and strike.
    finale: Vec<(usize, Strike)>,
    reverb: Reverb,
    limiter: Limiter,
    /// Strikes per second, smoothed.
    rate: f32,
    strikes: u32,
    /// Samples left and total length of the final fade.
    fade: Option<(usize, usize)>,
}

impl Synth {
    /// Delay of the output in samples.
    pub const LATENCY: usize = crate::limiter::LATENCY;

    pub fn new(timbre: Timbre) -> Self {
        Self {
            timbre,
            slots: std::array::from_fn(|_| Slot::default()),
            finale: Vec::new(),
            reverb: Reverb::new(),
            limiter: Limiter::new(),
            rate: 0.0,
            strikes: 0,
            fade: None,
        }
    }

    /// Strikes a note of the pentatonic scale.
    ///
    /// `velocity` is 0.0..=1.0; `pan` goes from -1.0 (left) to 1.0 (right).
    pub fn strike(&mut self, step: u32, velocity: f32, pan: f32) {
        // When strikes come fast, each is quieter and shorter. The total stays equally loud
        // and single notes stay audible instead of blurring into a hum.
        let busy = self.rate;
        self.rate += 1.0 / BUSY_SECONDS;
        self.start(Strike {
            timbre: self.timbre,
            hz: pentatonic_hz(step),
            velocity,
            pan,
            gain: 1.0 / (1.0 + busy / 10.0).sqrt(),
            length: 1.0 / (1.0 + busy / 25.0),
        });
    }

    /// Plays the ending: a rising chord that rings for a long time.
    pub fn finale(&mut self) {
        /// Pitch relative to C4, start in seconds, pan.
        const CHORD: [(f32, f32, f32); 8] = [
            (0.5, 0.0, 0.0),
            (1.0, 0.0, -0.3),
            (1.5, 0.07, 0.3),
            (2.0, 0.14, -0.5),
            (2.52, 0.21, 0.5),
            (3.0, 0.28, -0.7),
            (4.0, 0.36, 0.7),
            (4.0, 0.62, 0.0),
        ];
        /// Seconds until the lowest partials have fallen by 60 dB, for every timbre.
        const RING_SECONDS: f32 = 5.0;
        let root = pentatonic_hz(0);
        let partials = self.timbre.recipe().partials.iter();
        let longest = partials.map(|partial| partial.t60).fold(0.1, f32::max);
        self.finale.extend(CHORD.map(|(ratio, delay, pan)| {
            let strike = Strike {
                timbre: self.timbre,
                hz: root * ratio,
                velocity: 0.9,
                pan,
                gain: 0.5,
                length: RING_SECONDS / longest,
            };
            (samples(delay.into()), strike)
        }));
    }

    /// Fades everything to silence. The synth stays silent afterwards.
    pub fn fade_out(&mut self, seconds: f64) {
        let length = samples(seconds).max(1);
        self.fade.get_or_insert((length, length));
    }

    /// Number of notes that sound right now.
    pub fn active_voices(&self) -> usize {
        self.slots.iter().filter(|s| s.voice.is_some()).count()
    }

    /// Computes the next stereo sample.
    pub fn next_frame(&mut self) -> Frame {
        self.start_due_finale_notes();
        self.rate *= 1.0 - 1.0 / (BUSY_SECONDS * SAMPLE_RATE as f32);

        let mut dry = [0.0; 2];
        for slot in &mut self.slots {
            let Some(voice) = &mut slot.voice else {
                continue;
            };
            let [left, right] = voice.next();
            dry[0] += left;
            dry[1] += right;
            if voice.is_finished() {
                slot.voice = slot.waiting.take();
            }
        }

        let send = self.timbre.recipe().reverb;
        let wet = self.reverb.next(dry.map(|sample| sample * send));
        let mut out = [dry[0] + wet[0], dry[1] + wet[1]];
        if let Some((left, length)) = &mut self.fade {
            let gain = ramp(*left as f32 / *length as f32);
            out = out.map(|sample| sample * gain);
            *left = left.saturating_sub(1);
        }
        self.limiter.next(out)
    }

    fn start_due_finale_notes(&mut self) {
        let mut index = 0;
        while index < self.finale.len() {
            if self.finale[index].0 == 0 {
                let (_, strike) = self.finale.remove(index);
                self.start(strike);
            } else {
                self.finale[index].0 -= 1;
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

    #[test]
    fn never_more_than_32_voices_and_new_notes_still_start() {
        let mut synth = Synth::new(Timbre::Glass);
        let mut most = 0;
        for n in 0..200 {
            synth.strike(n % 13, 1.0, 0.0);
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
        let mut synth = Synth::new(Timbre::Marimba);
        for n in 0..500 {
            synth.strike(n % 13, 1.0, 0.0);
        }
        for _ in 0..2000 {
            synth.next_frame();
            assert!(synth.active_voices() <= MAX_VOICES);
        }
    }

    #[test]
    fn fades_to_exact_silence() {
        let mut synth = Synth::new(Timbre::Glass);
        synth.strike(0, 1.0, 0.0);
        for _ in 0..4800 {
            synth.next_frame();
        }
        synth.fade_out(0.05);
        for _ in 0..2400 + Synth::LATENCY + 1 {
            synth.next_frame();
        }
        assert_eq!(synth.next_frame(), [0.0; 2]);
    }
}
