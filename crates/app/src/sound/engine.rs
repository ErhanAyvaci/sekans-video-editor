//! The part that runs on the audio thread, and the queues that lead to it.
//!
//! Over there nothing allocates, frees or waits: voices are made and dropped by the interface, and
//! both queues have a fixed size and are only tried.

use std::sync::{
    Arc,
    atomic::{AtomicU32, AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender, TrySendError},
};

use sekans_audio::{Frame, SAMPLE_RATE};

const RATE: f64 = SAMPLE_RATE as f64;
/// Orders that fit into the queue.
const CAPACITY: u64 = 4096;
/// Room that cues leave for the other orders.
const RESERVE: u64 = 16;
/// Samples from full sound to silence and back (10 ms), so that nothing clicks.
const FADE: f32 = 480.0;

/// Something that can be played. Everything but dropping it happens on the audio thread, so
/// nothing in here may allocate, free or wait.
pub trait Voice: Send + 'static {
    /// Samples by which its sound comes late.
    const LATENCY: usize;
    type Change: Send + 'static;

    fn next_frame(&mut self) -> Frame;

    /// The second that comes next. `None` while there is nothing to play yet.
    fn position(&self) -> Option<f64>;

    fn change(&mut self, change: Self::Change);
}

pub enum Order<V: Voice> {
    /// Fades the old voice out and starts this one, which begins with silence. The number is
    /// reported back as soon as it is heard.
    Start(Box<V>, u32),
    /// Goes on after a pause, with a new number.
    Play(u32),
    /// Fades out and stands still.
    Pause,
    Change(V::Change),
}

/// What the audio thread reports back.
#[derive(Default)]
struct Report {
    /// Number of the start that `zero` belongs to.
    number: AtomicU32,
    /// Bits of the second, on the clock given to [`Engine::fill`], at which second 0 of the
    /// voice was or would have been heard.
    zero: AtomicU64,
    /// Orders taken from the queue.
    taken: AtomicU64,
}

/// Makes both ends of a new connection.
pub fn connect<V: Voice>() -> (Link<V>, Engine<V>) {
    let (orders, incoming) = mpsc::sync_channel(CAPACITY as usize);
    let (outgoing, waste) = mpsc::sync_channel(4);
    let report = Arc::new(Report::default());
    let link = Link {
        orders,
        waste,
        report: report.clone(),
        sent: 0,
    };
    let engine = Engine {
        orders: incoming,
        waste: outgoing,
        report,
        taken: 0,
        voice: None,
        next: None,
        old: None,
        number: 0,
        is_playing: false,
        gain: 0.0,
    };
    (link, engine)
}

/// The audio thread is gone.
#[derive(Debug)]
pub struct Gone;

/// The end of the interface.
pub struct Link<V: Voice> {
    orders: SyncSender<Order<V>>,
    waste: Receiver<Box<V>>,
    report: Arc<Report>,
    sent: u64,
}

impl<V: Voice> Link<V> {
    /// `false` if the queue is full.
    pub fn send(&mut self, order: Order<V>) -> Result<bool, Gone> {
        match self.orders.try_send(order) {
            Ok(()) => {
                self.sent += 1;
                Ok(true)
            }
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err(Gone),
        }
    }

    pub fn has_room(&self) -> bool {
        self.sent - self.report.taken.load(Ordering::Acquire) < CAPACITY - RESERVE
    }

    /// Second at which second 0 of the voice with this number was heard, once it plays.
    pub fn zero(&self, number: u32) -> Option<f64> {
        (self.report.number.load(Ordering::Acquire) == number)
            .then(|| f64::from_bits(self.report.zero.load(Ordering::Acquire)))
    }

    /// Drops voices that are no longer in use.
    pub fn clean(&self) {
        while self.waste.try_recv().is_ok() {}
    }
}

/// The end of the audio thread.
pub struct Engine<V: Voice> {
    orders: Receiver<Order<V>>,
    waste: SyncSender<Box<V>>,
    report: Arc<Report>,
    taken: u64,
    voice: Option<Box<V>>,
    /// Waits until `voice` has faded out.
    next: Option<(Box<V>, u32)>,
    /// Waits for room in `waste`.
    old: Option<Box<V>>,
    number: u32,
    is_playing: bool,
    gain: f32,
}

impl<V: Voice> Engine<V> {
    /// Computes the next stereo samples. `heard` is the second, on any steady clock, at which the
    /// first of them leaves the speakers.
    pub fn fill(&mut self, out: &mut [f32], heard: f64) {
        self.take_orders();
        let mut frames = 0;
        for frame in out.as_chunks_mut::<2>().0 {
            *frame = self.next_frame();
            frames += 1;
        }
        if self.is_playing
            && self.next.is_none()
            && let Some(position) = self.voice.as_ref().and_then(|voice| voice.position())
        {
            let delay = f64::from(frames) + V::LATENCY as f64;
            let zero = heard + delay / RATE - position;
            self.report.zero.store(zero.to_bits(), Ordering::Release);
            self.report.number.store(self.number, Ordering::Release);
        }
    }

    fn take_orders(&mut self) {
        if let Some(old) = self.old.take()
            && let Err(TrySendError::Full(old)) = self.waste.try_send(old)
        {
            self.old = Some(old);
        }
        // While voices change, what follows waits: it is meant for the new one.
        while self.next.is_none()
            && self.old.is_none()
            && let Ok(order) = self.orders.try_recv()
        {
            self.taken += 1;
            match order {
                Order::Start(voice, number) => {
                    self.next = Some((voice, number));
                    self.is_playing = true;
                    if self.gain == 0.0 {
                        self.change();
                    }
                }
                Order::Play(number) => {
                    self.number = number;
                    self.is_playing = true;
                }
                Order::Pause => self.is_playing = false,
                Order::Change(change) => {
                    if let Some(voice) = &mut self.voice {
                        voice.change(change);
                    }
                }
            }
        }
        self.report.taken.store(self.taken, Ordering::Release);
    }

    /// The new voice begins with silence, so it needs no fading in.
    fn change(&mut self) {
        if let Some((voice, number)) = self.next.take() {
            self.old = self.voice.replace(voice);
            self.number = number;
            self.gain = 1.0;
        }
    }

    fn next_frame(&mut self) -> Frame {
        let step = if self.is_playing && self.next.is_none() {
            1.0 / FADE
        } else {
            -1.0 / FADE
        };
        self.gain = (self.gain + step).clamp(0.0, 1.0);
        if self.gain == 0.0 {
            self.change();
        }
        match &mut self.voice {
            // At rest it stands still, and goes on from there.
            Some(voice) if self.gain > 0.0 => voice.next_frame().map(|sample| sample * self.gain),
            _ => [0.0; 2],
        }
    }
}

#[cfg(test)]
mod tests {
    use sekans_audio::{Cue, Note, Player as Synth, Sound, Source};
    use sekans_config::{SoundConfig, Timbre};

    use super::*;
    use crate::{allocations, sound::SynthChange};

    fn note(time: f64) -> Cue {
        Cue {
            time,
            sound: Sound::Note(Note {
                step: 6,
                velocity: 1.0,
                pan: 0.0,
                source: Source::Wall,
            }),
        }
    }

    fn synth() -> Box<Synth> {
        Box::new(Synth::new(&SoundConfig::default()))
    }

    /// Sound of so many milliseconds, computed in blocks as a sound card asks for them.
    fn listen(engine: &mut Engine<Synth>, milliseconds: usize) -> Vec<f32> {
        let mut out = vec![0.0; milliseconds * 96];
        for block in out.chunks_mut(960) {
            engine.fill(block, 0.0);
        }
        out
    }

    fn loudest(sound: &[f32]) -> f32 {
        sound
            .iter()
            .fold(0.0, |most, sample| most.max(sample.abs()))
    }

    /// Largest step from one sample to the next. A click is a very large one.
    fn steepest(sound: &[f32]) -> f32 {
        let steps = sound.iter().zip(&sound[2..]).map(|(a, b)| (a - b).abs());
        steps.fold(0.0, f32::max)
    }

    #[test]
    fn pausing_and_starting_over_make_no_click() {
        let (mut link, mut engine) = connect();
        let mut give = |order| assert!(link.send(order).unwrap());
        assert_eq!(loudest(&listen(&mut engine, 50)), 0.0);
        give(Order::Start(synth(), 1));
        (0..100).for_each(|n| give(Order::Change(SynthChange::Cue(note(f64::from(n) * 0.05)))));
        let mut sound = listen(&mut engine, 400);
        let normal = steepest(&sound);
        assert!(loudest(&sound) > 0.1);

        give(Order::Pause);
        let fading = listen(&mut engine, 20);
        assert!(loudest(&fading[..200]) > 0.01, "it fades, it is not cut");
        assert_eq!(loudest(&listen(&mut engine, 500)), 0.0);
        sound.extend(fading);
        give(Order::Play(2));
        sound.extend(listen(&mut engine, 100));
        assert!(loudest(&sound[sound.len() - 4800..]) > 0.05, "it goes on");

        give(Order::Start(synth(), 3));
        sound.extend(listen(&mut engine, 20));
        assert_eq!(
            loudest(&listen(&mut engine, 300)),
            0.0,
            "old notes are gone"
        );
        assert!(steepest(&sound) <= normal * 1.2);
    }

    #[test]
    fn the_audio_thread_never_touches_memory() {
        let (mut link, mut engine) = connect();
        let mut block = vec![0.0; 960];
        for round in 0..20 {
            let glass = SoundConfig {
                timbre: Timbre::Glass,
                volume: 0.5,
                ..SoundConfig::default()
            };
            for order in [
                Order::Start(synth(), round),
                Order::Pause,
                Order::Play(round),
                Order::Change(SynthChange::Sound(glass)),
                Order::Start(synth(), round),
            ] {
                assert!(link.send(order).unwrap());
            }
            while link.has_room() {
                assert!(
                    link.send(Order::Change(SynthChange::Cue(note(0.0))))
                        .unwrap()
                );
            }
            let before = allocations::count();
            for _ in 0..8 {
                engine.fill(&mut block, 0.0);
            }
            assert_eq!(allocations::count(), before);
            assert!(link.zero(round).is_some());
            assert!(link.has_room());
            // Voices are dropped here, on the side of the interface.
            link.clean();
            assert!(allocations::count() > before);
        }
    }

    #[test]
    fn without_anyone_to_drop_old_synthesizers_they_wait() {
        let (mut link, mut engine) = connect();
        for number in 0..20 {
            assert!(link.send(Order::Start(synth(), number)).unwrap());
        }
        let mut block = vec![0.0; 960];
        let before = allocations::count();
        for _ in 0..100 {
            engine.fill(&mut block, 0.0);
        }
        assert_eq!(allocations::count(), before);
        for _ in 0..100 {
            link.clean();
            engine.fill(&mut block, 0.0);
        }
        assert!(link.zero(19).is_some());
    }

    #[test]
    fn the_reported_zero_does_not_move_while_it_plays() {
        let (mut link, mut engine) = connect();
        assert!(link.send(Order::Start(synth(), 7)).unwrap());
        let mut block = vec![0.0; 960];
        for n in 0..50 {
            // Every block is heard 40 ms after it was computed.
            engine.fill(&mut block, 5.04 + f64::from(n) * 0.01);
            let zero = link.zero(7).unwrap();
            assert!((zero - 5.055).abs() < 1e-3, "{zero}");
        }
        assert_eq!(link.zero(8), None);
    }
}
