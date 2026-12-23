//! Mixes the sound of the timeline a little ahead of time.
//!
//! The sources are files, which must not be read on the audio thread. So the mixer runs on a
//! thread of its own and the audio thread only takes finished samples out of a [`Ring`]. What the
//! user changes is heard once the ring is empty, after at most 0.17 s.

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use sekans_audio::{Frame, Mixer, SAMPLE_RATE, Samples, Track};
use sekans_export::media::Proxy;

use super::{engine::Voice, tape::Tape};
use crate::editor::SmallCopy;

const RATE: f64 = SAMPLE_RATE as f64;
/// Samples that are mixed ahead (0.17 s).
const AHEAD: usize = 8192;
/// Samples that are mixed at once. An old mix fades into its successor within this time (10 ms).
const CHUNK: usize = 480;
/// How long to wait while the ring is full.
const PAUSE: Duration = Duration::from_millis(5);

/// One sound on the timeline, as in [`Track`].
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub start: u64,
    pub length: u64,
    pub volume: f32,
    pub fade_in: u64,
    pub fade_out: u64,
    pub continues: Option<usize>,
    pub piece: Piece,
}

/// Where a sound comes from, and the sample it begins with.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Not ready yet, or without any sound.
    Silence,
    Copy(Arc<SmallCopy>, u64),
    Tape(Arc<Tape>, u64),
}

/// Finished samples on their way to the audio thread. Each is a pair of `f32` in one number.
struct Ring {
    slots: Box<[AtomicU64]>,
    /// How many were written and taken so far.
    written: AtomicU64,
    taken: AtomicU64,
}

impl Ring {
    fn new() -> Self {
        Self {
            slots: (0..AHEAD).map(|_| AtomicU64::new(0)).collect(),
            written: AtomicU64::new(0),
            taken: AtomicU64::new(0),
        }
    }

    fn slot(&self, n: u64) -> &AtomicU64 {
        &self.slots[(n % AHEAD as u64) as usize]
    }

    fn has_room(&self) -> bool {
        let written = self.written.load(Ordering::Relaxed);
        written - self.taken.load(Ordering::Acquire) <= (AHEAD - CHUNK) as u64
    }

    fn write(&self, sound: &[Frame]) {
        let mut written = self.written.load(Ordering::Relaxed);
        for [left, right] in sound {
            let both = u64::from(left.to_bits()) << 32 | u64::from(right.to_bits());
            self.slot(written).store(both, Ordering::Relaxed);
            written += 1;
        }
        self.written.store(written, Ordering::Release);
    }

    fn take(&self) -> Option<Frame> {
        let taken = self.taken.load(Ordering::Relaxed);
        if taken == self.written.load(Ordering::Acquire) {
            return None;
        }
        let both = self.slot(taken).load(Ordering::Relaxed);
        self.taken.store(taken + 1, Ordering::Release);
        Some([(both >> 32) as u32, both as u32].map(f32::from_bits))
    }
}

/// The timeline from one place on, for the audio thread. Without new samples it waits in silence.
pub struct Stream {
    ring: Arc<Ring>,
    /// Sample of the timeline that comes next.
    next: u64,
    has_begun: bool,
}

impl Voice for Stream {
    const LATENCY: usize = 0;
    type Change = ();

    fn next_frame(&mut self) -> Frame {
        let Some(frame) = self.ring.take() else {
            return [0.0; 2];
        };
        self.next += 1;
        self.has_begun = true;
        frame
    }

    fn position(&self) -> Option<f64> {
        self.has_begun.then(|| self.next as f64 / RATE)
    }

    fn change(&mut self, (): ()) {}
}

pub enum Order {
    /// The whole timeline and its length.
    Mix(Vec<Part>, u64),
    Volume(usize, f32),
    Play(Supply),
    Rest,
}

/// The other end of a [`Stream`].
pub struct Supply {
    ring: Arc<Ring>,
    start: u64,
}

/// A stream that begins with sample `start` of the timeline.
pub fn stream(start: u64) -> (Stream, Supply) {
    let ring = Arc::new(Ring::new());
    let stream = Stream {
        ring: Arc::clone(&ring),
        next: start,
        has_begun: false,
    };
    (stream, Supply { ring, start })
}

/// Reads one part on the mixing thread.
enum Source {
    Silence,
    Copy(Rc<RefCell<Proxy>>, u64),
    Tape(Arc<Tape>, u64),
}

impl Samples for Source {
    fn read(&mut self, start: u64, out: &mut [Frame]) {
        match self {
            Self::Silence => {}
            // What cannot be read is silent. The picture reports the damaged file.
            Self::Copy(proxy, from) => {
                let _ = proxy.borrow_mut().read_sound(*from + start, out);
            }
            Self::Tape(tape, from) => tape.read(*from + start, out),
        }
    }
}

#[derive(Default)]
pub struct Feeder {
    parts: Vec<Part>,
    length: u64,
    /// Belongs to `parts` unless `is_stale`.
    mixer: Option<Mixer<Source>>,
    is_stale: bool,
    ring: Option<Arc<Ring>>,
    /// Sample of the timeline that is mixed next.
    position: u64,
    /// The next chunk begins in the middle of the sound.
    is_first: bool,
    open: Vec<(Arc<SmallCopy>, Rc<RefCell<Proxy>>)>,
}

impl Feeder {
    pub fn obey(&mut self, order: Order) {
        match order {
            Order::Mix(parts, length) => {
                (self.parts, self.length) = (parts, length);
                self.is_stale = true;
            }
            Order::Volume(index, volume) => {
                if let Some(part) = self.parts.get_mut(index) {
                    part.volume = volume;
                }
                if !self.is_stale
                    && let Some(mixer) = &mut self.mixer
                {
                    mixer.set_volume(index, volume);
                }
            }
            Order::Play(supply) => {
                self.ring = Some(supply.ring);
                self.position = supply.start;
                self.mixer = None;
                self.is_stale = true;
                self.is_first = true;
            }
            Order::Rest => {
                self.ring = None;
                self.mixer = None;
                self.is_stale = true;
                self.open.clear();
            }
        }
    }

    /// Mixes one chunk if there is room for it.
    pub fn feed(&mut self) -> bool {
        let Some(ring) = self.ring.clone() else {
            return false;
        };
        if !ring.has_room() {
            return false;
        }
        let mut old = None;
        if std::mem::take(&mut self.is_stale) {
            old = self.mixer.take();
            self.mixer = Some(self.build());
        }
        let Some(mixer) = &mut self.mixer else {
            return false;
        };
        let mut sound = [[0.0; 2]; CHUNK];
        mixer.fill(&mut sound);
        let share = |n: usize| (n as f32 + 0.5) / CHUNK as f32;
        if let Some(mut old) = old {
            let mut before = [[0.0; 2]; CHUNK];
            old.fill(&mut before);
            for (n, (new, old)) in sound.iter_mut().zip(before).enumerate() {
                for (new, old) in new.iter_mut().zip(old) {
                    *new = old + (*new - old) * share(n);
                }
            }
        }
        if std::mem::take(&mut self.is_first) {
            for (n, frame) in sound.iter_mut().enumerate() {
                *frame = frame.map(|sample| sample * share(n));
            }
        }
        ring.write(&sound);
        self.position += CHUNK as u64;
        true
    }

    fn build(&mut self) -> Mixer<Source> {
        let parts = std::mem::take(&mut self.parts);
        let mut open = Vec::new();
        let tracks = parts.iter().map(|part| Track {
            start: part.start,
            length: part.length,
            volume: part.volume,
            fade_in: part.fade_in,
            fade_out: part.fade_out,
            continues: part.continues,
            samples: match &part.piece {
                Piece::Silence => Source::Silence,
                Piece::Copy(copy, from) => self
                    .open(copy, &mut open)
                    .map_or(Source::Silence, |proxy| Source::Copy(proxy, *from)),
                Piece::Tape(tape, from) => Source::Tape(Arc::clone(tape), *from),
            },
        });
        let mut mixer = Mixer::new(tracks.collect(), self.length);
        mixer.seek(self.position);
        self.parts = parts;
        self.open = open;
        mixer
    }

    /// Every file is opened once. `used` are those of the new mixer.
    fn open(
        &self,
        copy: &Arc<SmallCopy>,
        used: &mut Vec<(Arc<SmallCopy>, Rc<RefCell<Proxy>>)>,
    ) -> Option<Rc<RefCell<Proxy>>> {
        let is_it = |(other, _): &&(Arc<SmallCopy>, _)| Arc::ptr_eq(other, copy);
        if let Some((_, proxy)) = used.iter().find(is_it) {
            return Some(Rc::clone(proxy));
        }
        let proxy = match self.open.iter().find(is_it) {
            Some((_, proxy)) => Rc::clone(proxy),
            None => Rc::new(RefCell::new(Proxy::open(&copy.path).ok()?)),
        };
        used.push((Arc::clone(copy), Rc::clone(&proxy)));
        Some(proxy)
    }
}

/// Starts the mixing thread. It ends when the sender is dropped.
pub fn start() -> Option<(Sender<Order>, JoinHandle<()>)> {
    let (sender, orders) = mpsc::channel();
    let run = move || run(&orders);
    let thread = thread::Builder::new().name("mixer".to_owned());
    Some((sender, thread.spawn(run).ok()?))
}

fn run(orders: &Receiver<Order>) {
    let mut feeder = Feeder::default();
    loop {
        // All at once: only the last mix counts.
        while let Ok(order) = orders.try_recv() {
            feeder.obey(order);
        }
        if feeder.feed() {
            continue;
        }
        let next = if feeder.ring.is_some() {
            orders.recv_timeout(PAUSE)
        } else {
            orders.recv().map_err(RecvTimeoutError::from)
        };
        match next {
            Ok(order) => feeder.obey(order),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{allocations, settings::store::tests::TestFolder, sound::tape::tests::tape};

    fn part(start: u64, length: u64, piece: Piece) -> Part {
        Part {
            start,
            length,
            volume: 1.0,
            fade_in: 0,
            fade_out: 0,
            continues: None,
            piece,
        }
    }

    /// Everything the audio thread hears while the feeder keeps up with it.
    fn listen(feeder: &mut Feeder, stream: &mut Stream, count: usize) -> Vec<f32> {
        let mut heard = Vec::with_capacity(count);
        while heard.len() < count {
            while feeder.feed() {}
            heard.extend((0..CHUNK).map(|_| stream.next_frame()[0]));
        }
        heard
    }

    fn steepest(sound: &[f32]) -> f32 {
        let steps = sound.windows(2).map(|pair| (pair[0] - pair[1]).abs());
        steps.fold(0.0, f32::max)
    }

    #[test]
    fn a_jump_is_heard_at_its_place_without_a_click() {
        let folder = TestFolder::new();
        // Rises slowly, so that every sample tells its place.
        let ramp = Arc::new(tape(&folder, 100_000, |n| n as f32 / 200_000.0));
        let mut feeder = Feeder::default();
        let parts = vec![part(10_000, 90_000, Piece::Tape(ramp, 5_000))];
        feeder.obey(Order::Mix(parts, 100_000));
        assert!(!feeder.feed(), "nobody listens");
        for start in [0, 60_000, 30_000] {
            let (mut stream, supply) = stream(start);
            assert_eq!(stream.position(), None);
            feeder.obey(Order::Play(supply));
            let heard = listen(&mut feeder, &mut stream, 20_000);
            assert!(steepest(&heard) < 0.01);
            for at in [2_000, 19_000] {
                let place = start as usize + at;
                let wanted = if place < 10_000 {
                    0.0
                } else {
                    (place - 5_000) as f32 / 200_000.0
                };
                assert!((heard[at] - wanted).abs() < 1e-3, "{start} {at}");
            }
            let position = stream.position().unwrap();
            assert_eq!(
                (position * RATE).round() as usize,
                start as usize + heard.len()
            );
        }
        feeder.obey(Order::Rest);
        assert!(!feeder.feed());
    }

    #[test]
    fn changes_are_heard_soon_and_without_a_click() {
        let folder = TestFolder::new();
        let level = |value: f32| Arc::new(tape(&folder, 200_000, move |_| value));
        let mix = |tape: Option<&Arc<Tape>>| {
            let piece = tape.map_or(Piece::Silence, |tape| Piece::Tape(Arc::clone(tape), 0));
            Order::Mix(vec![part(0, 200_000, piece)], 200_000)
        };
        let (low, high) = (level(0.2), level(0.5));
        let mut feeder = Feeder::default();
        let (mut stream, supply) = stream(1_000);
        feeder.obey(mix(None));
        feeder.obey(Order::Play(supply));
        assert_eq!(listen(&mut feeder, &mut stream, 10_000)[9_000], 0.0);
        let mut heard = Vec::new();
        for (order, wanted) in [
            // It was not ready before.
            (mix(Some(&low)), 0.2),
            (mix(Some(&high)), 0.5),
            (Order::Volume(0, 0.5), 0.25),
            (mix(None), 0.0),
        ] {
            feeder.obey(order);
            heard.extend(listen(&mut feeder, &mut stream, AHEAD + 2 * CHUNK));
            assert!((heard.last().unwrap() - wanted).abs() < 1e-3, "{wanted}");
        }
        assert!(steepest(&heard) < 0.01, "{}", steepest(&heard));
    }

    #[test]
    fn the_audio_thread_only_takes_and_waits_when_there_is_nothing() {
        let mut feeder = Feeder::default();
        let (mut stream, supply) = stream(0);
        feeder.obey(Order::Mix(Vec::new(), 1_000_000));
        feeder.obey(Order::Play(supply));
        while feeder.feed() {}
        let before = allocations::count();
        for _ in 0..2 * AHEAD {
            stream.next_frame();
        }
        assert_eq!(allocations::count(), before);
        // It stands still instead of running ahead of the sound.
        let position = stream.position().unwrap() * RATE;
        assert!(position <= AHEAD as f64 && position > (AHEAD - 2 * CHUNK) as f64);
    }

    #[test]
    fn a_copy_is_heard_from_its_place_on() {
        let folder = TestFolder::new();
        let copy = crate::editor::live_tests::copy_of_a_beep(&folder);
        let mut wanted = vec![[0.0; 2]; 9_600];
        let mut proxy = Proxy::open(&copy.path).unwrap();
        proxy.read_sound(8_000 + 4_800, &mut wanted).unwrap();
        assert!(wanted.iter().any(|frame| frame[0] > 0.05));

        let mut feeder = Feeder::default();
        let parts = vec![part(20_000, 30_000, Piece::Copy(copy, 8_000))];
        feeder.obey(Order::Mix(parts, 50_000));
        let (mut stream, supply) = stream(24_800);
        feeder.obey(Order::Play(supply));
        let heard = listen(&mut feeder, &mut stream, wanted.len());
        // It fades in at first.
        for n in CHUNK..wanted.len() {
            assert!((heard[n] - wanted[n][0]).abs() < 1e-4, "{n}");
        }
    }

    #[test]
    fn a_copy_that_cannot_be_opened_is_silent() {
        let mut feeder = Feeder::default();
        let copy = crate::editor::pictures_tests::copy("yok");
        let (mut stream, supply) = stream(0);
        feeder.obey(Order::Mix(
            vec![part(0, 5_000, Piece::Copy(copy, 0))],
            5_000,
        ));
        feeder.obey(Order::Play(supply));
        let heard = listen(&mut feeder, &mut stream, 6_000);
        assert!(heard.iter().all(|sample| *sample == 0.0));
    }
}
