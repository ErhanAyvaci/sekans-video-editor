use std::f32::consts::FRAC_PI_2;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use crate::limiter::{LATENCY, Limiter};
use crate::{Frame, wav};

/// Shortest rise and fall of a part in samples (4 ms), so that a cut makes no click.
const EDGE: u64 = 192;

/// A new volume is reached after this many samples (10 ms).
const GLIDE: u64 = 480;

/// Samples and volumes are cut to this, so that no sum can become infinite.
const LOUDEST: f32 = 16.0;

/// Largest piece that is asked from a source at once.
const BLOCK: usize = 256;

/// The sound of a [`Track`].
///
/// [`Mixer::fill`] calls this, usually on the audio thread: it must not wait or allocate there.
pub trait Samples {
    /// Writes the sound from sample `start` of the part on. `out` comes filled with silence, so
    /// a source that has ended leaves the rest as it is. Calls follow each other without a gap,
    /// except after [`Mixer::seek`].
    fn read(&mut self, start: u64, out: &mut [Frame]);
}

impl<S: Samples + ?Sized> Samples for Box<S> {
    fn read(&mut self, start: u64, out: &mut [Frame]) {
        (**self).read(start, out);
    }
}

/// Sound in memory. Several parts can share it.
#[derive(Debug, Clone)]
pub struct Memory {
    pub sound: Arc<[Frame]>,
    /// The part begins with this sample of `sound`.
    pub offset: u64,
}

impl Samples for Memory {
    fn read(&mut self, start: u64, out: &mut [Frame]) {
        let from = usize::try_from(self.offset.saturating_add(start)).unwrap_or(usize::MAX);
        let rest = self.sound.get(from..).unwrap_or_default();
        let count = rest.len().min(out.len());
        out[..count].copy_from_slice(&rest[..count]);
    }
}

/// One part on the timeline. All times are in samples; a video frame has 800.
#[derive(Debug, Clone)]
pub struct Track<S> {
    pub start: u64,
    pub length: u64,
    /// 1.0 leaves the sound as it is. Negative and invalid values are silent.
    pub volume: f32,
    /// If both fades together are longer than the part, they shrink in proportion.
    pub fade_in: u64,
    pub fade_out: u64,
    /// Index of the track whose sound goes on in this one, as after splitting a clip.
    ///
    /// Such a seam gets no edges, so it cannot be heard; different volumes glide into each
    /// other. The mark is ignored if the other track does not end exactly where this one starts
    /// or if there is a fade at the seam. Whether the sound really goes on is up to the caller.
    pub continues: Option<usize>,
    pub samples: S,
}

/// A volume on its way to a new value.
#[derive(Clone, Copy)]
struct Volume {
    from: f32,
    to: f32,
    left: u64,
}

impl Volume {
    fn new(value: f32) -> Self {
        let to = if value.is_finite() {
            value.clamp(0.0, LOUDEST)
        } else {
            0.0
        };
        Self {
            from: to,
            to,
            left: 0,
        }
    }

    /// The value `n` samples from now.
    fn at(self, n: u64) -> f32 {
        if n >= self.left {
            self.to
        } else {
            self.from + (self.to - self.from) * (n as f32 / self.left as f32)
        }
    }

    fn advance(&mut self, n: u64) {
        self.from = self.at(n);
        self.left = self.left.saturating_sub(n);
    }
}

/// A [`Track`] that is ready to play.
struct Part<S> {
    start: u64,
    length: u64,
    fade_in: u64,
    fade_out: u64,
    previous: Option<usize>,
    volume: Volume,
    samples: S,
}

impl<S> Part<S> {
    /// Equal power: two parts that fade into each other keep their loudness.
    fn fade(&self, n: u64) -> f32 {
        let curve = |n: u64, length: u64| {
            if n < length {
                ((n as f32 + 0.5) / length as f32 * FRAC_PI_2).sin()
            } else {
                1.0
            }
        };
        curve(n, self.fade_in) * curve(self.length - 1 - n, self.fade_out)
    }
}

/// Plays the parts of a timeline together, for the preview and for the export.
///
/// The output lies exactly on the timeline: the look-ahead of the limiter is already made up
/// for. After [`new`](Self::new), nothing in here allocates, locks or panics.
pub struct Mixer<S> {
    parts: Vec<Part<S>>,
    length: u64,
    /// Next sample to read; [`LATENCY`] ahead of the output.
    ahead: u64,
    limiter: Limiter,
}

impl<S: Samples> Mixer<S> {
    /// `length` is the end of the timeline; parts that go beyond it end there,
    /// with their fade-out.
    pub fn new(tracks: Vec<Track<S>>, length: u64) -> Self {
        let within = |track: &Track<S>| track.length.min(length.saturating_sub(track.start));
        let previous: Vec<Option<usize>> = tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                track.continues.filter(|&other| {
                    other != index
                        && track.fade_in == 0
                        && within(track) > 0
                        && tracks.get(other).is_some_and(|other| {
                            other.fade_out == 0
                                && other.start.checked_add(other.length) == Some(track.start)
                        })
                })
            })
            .collect();
        let parts = tracks.into_iter().enumerate().map(|(index, track)| {
            let length = within(&track);
            let (mut fade_in, mut fade_out) = (track.fade_in, track.fade_out);
            let both = fade_in as f64 + fade_out as f64;
            if both > length as f64 {
                fade_in = (length as f64 * (fade_in as f64 / both)) as u64;
                fade_out = length.saturating_sub(fade_in);
            }
            // After shrinking: a long fade on one side must not take the edge from the other.
            let edge = |joined: bool| if joined { 0 } else { EDGE };
            fade_in = fade_in.max(edge(previous[index].is_some()));
            fade_out = fade_out.max(edge(previous.contains(&Some(index))));
            Part {
                start: track.start,
                length,
                fade_in,
                fade_out,
                previous: previous[index],
                volume: Volume::new(track.volume),
                samples: track.samples,
            }
        });
        let mut mixer = Self {
            parts: parts.collect(),
            length,
            ahead: 0,
            limiter: Limiter::new(),
        };
        mixer.seek(0);
        mixer
    }

    /// Length of the timeline in samples.
    pub fn length(&self) -> u64 {
        self.length
    }

    /// The timeline sample that [`fill`](Self::fill) gives next; stays at the end.
    pub fn position(&self) -> u64 {
        self.ahead.saturating_sub(LATENCY as u64).min(self.length)
    }

    /// Changes the volume of a track without a click. `track` is its index in [`new`](Self::new).
    pub fn set_volume(&mut self, track: usize, volume: f32) {
        if let Some(part) = self.parts.get_mut(track) {
            part.volume = Volume {
                from: part.volume.from,
                left: GLIDE,
                ..Volume::new(volume)
            };
        }
    }

    /// Goes on at another place of the timeline. Reads a few milliseconds from every source
    /// that plays there.
    pub fn seek(&mut self, sample: u64) {
        self.ahead = sample.min(self.length);
        self.limiter.reset();
        for part in &mut self.parts {
            part.volume.left = 0;
            part.volume.from = part.volume.to;
        }
        self.fill(&mut [[0.0; 2]; LATENCY]);
    }

    /// Replaces `out` with the next samples. After the end of the timeline they are silent.
    pub fn fill(&mut self, out: &mut [Frame]) {
        for block in out.chunks_mut(BLOCK) {
            block.fill([0.0; 2]);
            for index in 0..self.parts.len() {
                self.add(index, block);
            }
            for part in &mut self.parts {
                part.volume.advance(block.len() as u64);
            }
            self.ahead = self.ahead.saturating_add(block.len() as u64);
            for frame in block {
                *frame = self.limiter.next(*frame);
            }
        }
    }

    /// Adds one part to a block that starts at `self.ahead`.
    fn add(&mut self, index: usize, block: &mut [Frame]) {
        let before = self.parts[index]
            .previous
            .map(|previous| self.parts[previous].volume);
        let part = &mut self.parts[index];
        let skipped = part.start.saturating_sub(self.ahead);
        let first = self.ahead.saturating_sub(part.start);
        if skipped >= block.len() as u64 || first >= part.length {
            return;
        }
        let block = &mut block[skipped as usize..];
        let count = (part.length - first).min(block.len() as u64) as usize;
        let mut buffer = [[0.0; 2]; BLOCK];
        let sound = &mut buffer[..count];
        part.samples.read(first, sound);

        let glide = GLIDE.min(part.length);
        for ((out, frame), k) in block.iter_mut().zip(sound).zip(0..) {
            let n = first + k;
            let mut volume = part.volume.at(skipped + k);
            if let Some(before) = before
                && n < glide
            {
                let before = before.at(skipped + k);
                volume = before + (volume - before) * (n as f32 / glide as f32);
            }
            let gain = volume * part.fade(n);
            for (out, sample) in out.iter_mut().zip(frame) {
                if sample.is_finite() {
                    *out += sample.clamp(-LOUDEST, LOUDEST) * gain;
                }
            }
        }
    }
}

/// Writes the whole timeline as a 16-bit stereo WAV file, replacing an existing one.
///
/// Only about a second of sound is in memory at a time. `progress` gets the number of samples
/// written so far. If it returns `Break`, so does this function. A file that was not completed
/// is deleted.
pub fn mix_down<S: Samples>(
    mixer: &mut Mixer<S>,
    path: &Path,
    progress: impl FnMut(u64) -> ControlFlow<()>,
) -> io::Result<ControlFlow<()>> {
    let header = wav::header(mixer.length())?;
    let file = File::create(path)?;
    let result = write_all(mixer, file, &header, progress);
    if !matches!(result, Ok(ControlFlow::Continue(()))) {
        // The reason for stopping matters more than a file that cannot be deleted.
        let _ = std::fs::remove_file(path);
    }
    result
}

fn write_all<S: Samples>(
    mixer: &mut Mixer<S>,
    file: File,
    header: &[u8],
    mut progress: impl FnMut(u64) -> ControlFlow<()>,
) -> io::Result<ControlFlow<()>> {
    const CHUNK: u64 = 48_000;
    let mut file = BufWriter::new(file);
    file.write_all(header)?;
    let mut sound = vec![[0.0; 2]; CHUNK.min(mixer.length()) as usize];
    mixer.seek(0);
    while mixer.position() < mixer.length() {
        let count = CHUNK.min(mixer.length() - mixer.position()) as usize;
        mixer.fill(&mut sound[..count]);
        wav::write_samples(&mut file, &sound[..count])?;
        if progress(mixer.position()).is_break() {
            return Ok(ControlFlow::Break(()));
        }
    }
    file.flush()?;
    Ok(ControlFlow::Continue(()))
}
