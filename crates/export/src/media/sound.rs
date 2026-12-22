use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use sekans_audio::{Frame, SAMPLE_RATE};

use super::frames::seek_args;
use super::inspect::SoundTrack;
use super::{FPS, MediaFile, SAMPLES_PER_FRAME, args, blame};
use crate::process::{Output, Process};
use crate::{CancelToken, ExportError, FfmpegTools};

/// Bytes of one stereo sample from FFmpeg.
const SAMPLE_BYTES: usize = 8;

/// Reads the sound of a file as 48 kHz stereo. Dropping it stops FFmpeg.
#[derive(Debug)]
pub struct SoundSource {
    path: PathBuf,
    running: Option<(Process, Output)>,
    /// Stereo samples that are still to be handed out.
    left: u64,
    bytes: Vec<u8>,
}

impl SoundSource {
    /// Speeds in percent that [`open`](Self::open) takes.
    pub const SPEEDS: std::ops::RangeInclusive<u32> = 25..=400;

    /// Starts at frame `from` of the file and gives the sound for `frames` frames of the result,
    /// which at `speed` percent use up `frames * speed / 100` frames of the file. The pitch stays.
    ///
    /// The result always has [`SAMPLES_PER_FRAME`] samples per frame. Where the file has no
    /// sound, it is silent.
    pub fn open(
        tools: &FfmpegTools,
        media: &MediaFile,
        from: u64,
        frames: u64,
        speed: u32,
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        if !Self::SPEEDS.contains(&speed) {
            return Err(ExportError::Speed(speed));
        }
        media.check_unchanged()?;
        let running = match &media.sound {
            Some(track) if frames > 0 && from < media.frames => {
                let args = sound_args(media, track, from, speed);
                let mut process = tools.read_ffmpeg(&args, cancel)?;
                let output = process.take_output();
                Some((process, output))
            }
            _ => None,
        };
        Ok(Self {
            path: media.path.clone(),
            running,
            left: frames * SAMPLES_PER_FRAME as u64,
            bytes: Vec::new(),
        })
    }

    /// Fills `sound` from the start and returns how many samples it got. Less than its length
    /// means that this was the end.
    pub fn read(&mut self, sound: &mut [Frame]) -> Result<usize, ExportError> {
        let count = usize::try_from(self.left).map_or(sound.len(), |left| left.min(sound.len()));
        let sound = &mut sound[..count];
        let mut filled = 0;
        if let Some((process, output)) = &mut self.running {
            self.bytes.clear();
            let wanted = count * SAMPLE_BYTES;
            // An error is the end of FFmpeg as well.
            let _ = output.take(wanted as u64).read_to_end(&mut self.bytes);
            for (sample, bytes) in sound
                .iter_mut()
                .zip(self.bytes.as_chunks::<4>().0.chunks(2))
            {
                if let [left, right] = bytes {
                    *sample = [f32::from_le_bytes(*left), f32::from_le_bytes(*right)];
                    filled += 1;
                }
            }
            if filled < count {
                process
                    .wait(Duration::ZERO)
                    .map_err(|error| blame(&self.path, error))?;
                self.running = None;
            }
        }
        sound[filled..].fill([0.0; 2]);
        self.left -= count as u64;
        if self.left == 0 {
            self.running = None;
        }
        Ok(count)
    }

    /// Reads everything that is left.
    pub fn read_all(&mut self) -> Result<Vec<Frame>, ExportError> {
        let mut sound = vec![[0.0; 2]; self.left as usize];
        self.read(&mut sound)?;
        Ok(sound)
    }
}

fn sound_args(media: &MediaFile, track: &SoundTrack, from: u64, speed: u32) -> Vec<PathBuf> {
    /// Compressed sound needs some time before the first sample that is right.
    const LEAD_IN_US: i64 = 1_000_000;
    let start = media.time_of(from) - tempo_lead(speed);
    let mut list = args(["-nostdin", "-v", "error", "-copyts"]).to_vec();
    if from > 0
        && let Some(time) = media.seek.point(start - LEAD_IN_US)
    {
        list.extend(seek_args(time));
    }
    list.push("-i".into());
    list.push(media.path.clone());
    let (map, filters) = (
        format!("0:{}", track.index),
        filters(start, track.mono, speed),
    );
    list.extend(args(["-map", &map, "-af", &filters]));
    list.extend(args(["-f", "f32le", "pipe:1"]));
    list
}

fn filters(start: i64, mono: bool, speed: u32) -> String {
    let start = start as f64 / 1e6;
    // FFmpeg would make a mono sound 3 dB quieter.
    let stereo = if mono { "pan=stereo|c0=c0|c1=c0," } else { "" };
    // Moves `start` to 0, cuts what comes before and fills gaps, also the one before a sound that
    // starts late, with silence.
    let mut filters = format!(
        "asetpts=round(PTS-({start:.6})/TB),atrim=start=0,{stereo}\
         aresample={SAMPLE_RATE}:async=1:min_comp=0.00001:first_pts=0,\
         aformat=sample_fmts=flt:channel_layouts=stereo"
    );
    // `atempo` takes the sound apart into pieces of 43 ms. When these are spread out, a beep moves
    // by several frames, so slow sound gets pieces of half that length: the filter goes by the
    // sample rate it is told.
    let short = speed < 100;
    if short {
        filters += &format!(",asetrate={}", SAMPLE_RATE / 2);
    }
    for factor in tempo_steps(speed) {
        filters += &format!(",atempo={factor}");
    }
    if short {
        filters += &format!(",asetrate={SAMPLE_RATE}");
    }
    filters
}

/// `atempo` gives sounds a little early. This is by how much of the file, in microseconds, it has
/// to start before the wanted place to make up for it. Measured with beeps at many speeds; what
/// remains is at most one frame down to half speed and 0.4 frames of the file below that.
fn tempo_lead(speed: u32) -> i64 {
    let factor = f64::from(speed) / 100.0;
    let frames = match speed {
        100 => 0.0,
        ..100 => 0.8 - 0.45 * factor,
        _ => 0.4 * factor,
    };
    (frames * 1e6 / FPS as f64) as i64
}

/// Splits a speed into factors for `atempo`, which leaves out parts of the sound above 2.
fn tempo_steps(speed: u32) -> Vec<f64> {
    let mut rest = f64::from(speed) / 100.0;
    let mut steps = Vec::new();
    while !(0.5..=2.0).contains(&rest) {
        let step = if rest > 2.0 { 2.0 } else { 0.5 };
        steps.push(step);
        rest /= step;
    }
    if rest != 1.0 {
        steps.push(rest);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_are_split_into_supported_factors() {
        assert!(tempo_steps(100).is_empty());
        for speed in SoundSource::SPEEDS {
            let steps = tempo_steps(speed);
            assert!(steps.iter().all(|step| (0.5..=2.0).contains(step)));
            let product: f64 = steps.iter().product();
            assert!((product - f64::from(speed) / 100.0).abs() < 1e-9);
        }
    }
}
