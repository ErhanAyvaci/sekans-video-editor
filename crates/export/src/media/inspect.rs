use std::fs;
use std::io::{BufRead, BufReader};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread::{self, ScopedJoinHandle};
use std::time::{Duration, SystemTime};

use super::{FPS, args, blame};
use crate::{CancelToken, ExportError, FfmpegTools};

/// Formats in which FFmpeg finds a position exactly. In the others it lands somewhere near it.
const EXACT_SEEK: [&str; 5] = ["mov", "matroska", "wav", "flac", "ogg"];
/// How much later than its place on the 60 FPS grid a picture may come and still count as on
/// time, in microseconds (0.09 frames). Many formats round to milliseconds. An odd value, so that
/// no usual time base has a picture exactly on the limit.
const TOLERANCE_US: f64 = 1499.17;
/// [`TOLERANCE_US`] in the time base of the frame filter, 1/6000000 s.
pub(super) const TOLERANCE_TICKS: i64 = 8995;

/// What a media file holds. Made by [`inspect`].
#[derive(Debug, Clone, PartialEq)]
pub struct MediaFile {
    /// Absolute path.
    pub path: PathBuf,
    /// `None` for a file with nothing but sound. A cover picture is not a video.
    pub video: Option<VideoTrack>,
    /// Length at 60 frames per second. [`FrameSource`](super::FrameSource) gives exactly this
    /// many frames.
    pub frames: u64,
    pub has_sound: bool,
    pub(super) stamp: Stamp,
    pub(super) sound: Option<SoundTrack>,
    /// Time stamp of frame 0 in microseconds.
    pub(super) origin: i64,
    pub(super) seek: Seek,
}

/// The pictures of a [`MediaFile`].
#[derive(Debug, Clone, PartialEq)]
pub struct VideoTrack {
    /// Size on the screen: turned upright, with square pixels.
    pub width: u32,
    pub height: u32,
    /// HLG or PQ video.
    pub hdr: bool,
    /// Whether HDR colours are converted for normal screens. If `hdr` is set and this is not, the
    /// installed FFmpeg lacks the filters and the colours look pale.
    pub tone_mapped: bool,
    pub(super) index: u32,
    pub(super) transfer: String,
    /// Large videos without colour information are BT.709, but FFmpeg assumes BT.601.
    pub(super) assume_bt709: bool,
    /// Frame at which the last picture appears.
    pub(super) last_start: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SoundTrack {
    pub index: u32,
    pub mono: bool,
}

/// Identifies the content of a file without reading it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Stamp {
    pub bytes: u64,
    /// Nanoseconds since 1970.
    pub modified: u128,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self, ExportError> {
        let open_error = |source| ExportError::MediaOpen {
            path: path.to_path_buf(),
            source,
        };
        let data = fs::metadata(path).map_err(open_error)?;
        if !data.is_file() {
            return Err(ExportError::MediaEmpty(path.to_path_buf()));
        }
        let modified = data.modified().map_err(open_error)?;
        Ok(Self {
            bytes: data.len(),
            modified: modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos(),
        })
    }
}

/// How to start in the middle of a file.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Seek {
    /// Ask FFmpeg for the time itself. Only right for sound.
    Exact,
    /// Go to a key frame. FFmpeg does not find the right one itself if pictures that come after
    /// it in the file are shown before it.
    Keys {
        /// In microseconds, in order.
        times: Vec<i64>,
        /// How many key frames to go further back, because FFmpeg may land after the one it was
        /// told.
        spare: usize,
    },
    /// Read from the beginning.
    Never,
}

impl Seek {
    /// Where to start reading for a picture or sound at `target`. `None` means the beginning.
    pub fn point(&self, target: i64) -> Option<i64> {
        match self {
            Self::Exact => Some(target),
            Self::Keys { times, spare } => {
                let before = times.partition_point(|key| *key <= target);
                before.checked_sub(1 + spare).map(|index| times[index])
            }
            Self::Never => None,
        }
    }
}

impl MediaFile {
    /// Fails if the file has been moved or replaced since it was inspected.
    pub fn check_unchanged(&self) -> Result<(), ExportError> {
        if Stamp::of(&self.path)? == self.stamp {
            Ok(())
        } else {
            Err(ExportError::MediaChanged(self.path.clone()))
        }
    }

    /// Time stamp of a frame in microseconds.
    pub(super) fn time_of(&self, frame: u64) -> i64 {
        self.origin + (frame as f64 * 1e6 / FPS as f64).round() as i64
    }
}

/// Finds out what a file holds. A file that cannot be used gives an error that says why.
///
/// The length is not taken from the header, which is often wrong. All packets are listed without
/// decoding them, and the last picture with its duration gives the end. This reads the whole file
/// once, a few seconds for a gigabyte.
pub fn inspect(
    tools: &FfmpegTools,
    path: &Path,
    cancel: &CancelToken,
) -> Result<MediaFile, ExportError> {
    let path = std::path::absolute(path).map_err(|source| ExportError::MediaOpen {
        path: path.to_path_buf(),
        source,
    })?;
    let stamp = Stamp::of(&path)?;
    let (format, streams) = list_streams(tools, &path, cancel)?;
    let picture_file = format == "image2" || format.ends_with("_pipe");
    let video = streams.iter().find(|stream| stream.is("video"));
    let video = video.filter(|_| !picture_file);
    let hdr = video
        .is_some_and(|stream| matches!(stream.transfer.as_str(), "smpte2084" | "arib-std-b67"));
    let Some(main) = video.or(streams.iter().find(|stream| stream.is("audio"))) else {
        return Err(ExportError::MediaEmpty(path));
    };

    // Starting FFmpeg takes most of the time, so everything runs at once.
    let (picture, sound, timeline, tone_mapped) = thread::scope(|scope| {
        let picture = scope.spawn(|| match video {
            Some(stream) => first_output(tools, &path, stream.index, "v", cancel),
            None => Ok(None),
        });
        let sound = scope.spawn(|| find_sound(tools, &path, &streams, cancel));
        let tone_mapped = scope.spawn(|| Ok::<_, ExportError>(hdr && can_tone_map(tools, cancel)?));
        let timeline = Timeline::read(tools, &path, main.index, cancel);
        // The first error is the one that is reported.
        Ok::<_, ExportError>((
            joined(picture)?,
            joined(sound)?,
            timeline?,
            joined(tone_mapped)?,
        ))
    })?;

    let exact = EXACT_SEEK
        .iter()
        .any(|name| format.split(',').any(|part| part == *name));
    let (first, video, seek) = if let Some(stream) = video {
        let first = picture
            .filter(|first| first.width > 0 && first.height > 0)
            .ok_or_else(|| ExportError::MediaUnsupported {
                path: path.clone(),
                detail: format!("video codec: {:?}", stream.codec),
            })?;
        let video = VideoTrack {
            width: first.width,
            height: first.height,
            hdr,
            tone_mapped,
            index: stream.index,
            transfer: stream.transfer.clone(),
            assume_bt709: matches!(stream.matrix.as_str(), "" | "unknown")
                && first.width.max(first.height) >= 1280,
            last_start: timeline.last_start(first.time),
        };
        let seek = if timeline.exact_times {
            Seek::Keys {
                times: timeline.keys.clone(),
                spare: if exact { 0 } else { 2 },
            }
        } else {
            Seek::Never
        };
        (first, Some(video), seek)
    } else if let Some((_, first)) = &sound {
        let seek = if exact && timeline.exact_times {
            Seek::Exact
        } else {
            Seek::Never
        };
        (*first, None, seek)
    } else {
        return Err(ExportError::MediaUnsupported {
            path,
            detail: format!("audio codec: {:?}", main.codec),
        });
    };
    Ok(MediaFile {
        video,
        frames: timeline.frames(first.time),
        has_sound: sound.is_some(),
        sound: sound.map(|(track, _)| track),
        origin: first.time,
        seek,
        stamp,
        path,
    })
}

fn joined<T>(thread: ScopedJoinHandle<T>) -> T {
    thread.join().unwrap_or_else(|panic| resume_unwind(panic))
}

/// Finds the first sound that can be decoded. The header may promise sound that is not there, and
/// phones add sounds in formats of their own.
fn find_sound(
    tools: &FfmpegTools,
    path: &Path,
    streams: &[Stream],
    cancel: &CancelToken,
) -> Result<Option<(SoundTrack, First)>, ExportError> {
    let known = |stream: &&Stream| stream.is("audio") && !stream.codec.is_empty();
    for stream in streams.iter().filter(known) {
        match first_output(tools, path, stream.index, "a", cancel) {
            Ok(Some(first)) => {
                let track = SoundTrack {
                    index: stream.index,
                    mono: stream.channels == 1,
                };
                return Ok(Some((track, first)));
            }
            Ok(None) | Err(ExportError::MediaUnsupported { .. } | ExportError::Stalled { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

#[derive(Debug, Default)]
struct Stream {
    index: u32,
    kind: String,
    codec: String,
    channels: u32,
    transfer: String,
    matrix: String,
    cover: bool,
}

impl Stream {
    fn is(&self, kind: &str) -> bool {
        self.kind == kind && !self.cover
    }
}

/// Returns the format names and the streams.
fn list_streams(
    tools: &FfmpegTools,
    path: &Path,
    cancel: &CancelToken,
) -> Result<(String, Vec<Stream>), ExportError> {
    const ENTRIES: &str = "format=format_name:stream=index,codec_type,codec_name,channels,\
        color_transfer,color_space:stream_disposition=attached_pic";
    let mut list = args(["-v", "error", "-show_entries", ENTRIES, "-of", "compact"]).to_vec();
    list.extend(["-i".into(), path.to_path_buf()]);
    let output = tools
        .run_ffprobe(&list, cancel)
        .map_err(|error| blame(path, error))?;

    let (mut format, mut streams) = (String::new(), Vec::new());
    for line in String::from_utf8_lossy(&output).lines() {
        if line.starts_with("format|") {
            format = field(line, "format_name").to_owned();
        } else if line.starts_with("stream|") {
            streams.push(Stream {
                index: field(line, "index").parse().unwrap_or(0),
                kind: field(line, "codec_type").to_owned(),
                codec: Some(field(line, "codec_name"))
                    .filter(|name| !matches!(*name, "unknown" | "none"))
                    .unwrap_or_default()
                    .to_owned(),
                channels: field(line, "channels").parse().unwrap_or(0),
                transfer: field(line, "color_transfer").to_owned(),
                matrix: field(line, "color_space").to_owned(),
                cover: field(line, "disposition:attached_pic") == "1",
            });
        }
    }
    Ok((format, streams))
}

/// Finds `name=value` in a line of ffprobe's compact format.
fn field<'a>(line: &'a str, name: &str) -> &'a str {
    line.trim_end()
        .split('|')
        .filter_map(|part| part.split_once('='))
        .find(|(key, _)| *key == name)
        .map_or("", |(_, value)| value)
}

/// The first thing that comes out of a stream.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct First {
    /// Microseconds.
    time: i64,
    width: u32,
    height: u32,
}

/// Decodes the first picture or sound of a stream. This proves that the stream is readable, and
/// the result is certain where headers are not: FFmpeg has turned the picture upright.
fn first_output(
    tools: &FfmpegTools,
    path: &Path,
    index: u32,
    kind: &str,
    cancel: &CancelToken,
) -> Result<Option<First>, ExportError> {
    let mut list = args(["-nostdin", "-v", "error", "-copyts", "-i"]).to_vec();
    list.push(path.to_path_buf());
    let (map, limit) = (format!("0:{index}"), format!("-frames:{kind}"));
    list.extend(args(["-map", &map, &limit, "1"]));
    if kind == "v" {
        list.extend(args(["-fps_mode", "passthrough"]));
        list.extend(args(["-enc_time_base", "1:1000000"]));
    }
    list.extend(args(["-f", "framecrc", "pipe:1"]));
    let output = tools
        .run_ffmpeg(&list, cancel)
        .map_err(|error| blame(path, error))?;
    Ok(parse_first(&String::from_utf8_lossy(&output)))
}

/// Parses the report of FFmpeg's `framecrc` format.
fn parse_first(text: &str) -> Option<First> {
    let header = |name: &str| {
        let start = format!("#{name} 0: ");
        text.lines().find_map(|line| line.strip_prefix(&start))
    };
    let pair = |text: &str, separator| -> Option<(f64, f64)> {
        let (a, b) = text.trim().split_once(separator)?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let line = text.lines().find(|line| line.starts_with("0,"))?;
    let pts: f64 = line.split(',').nth(2)?.trim().parse().ok()?;
    let (num, den) = pair(header("tb")?, '/')?;
    let size = header("dimensions").and_then(|text| pair(text, 'x'));
    let (width, height) = size.unwrap_or_default();
    let aspect = header("sar")
        .and_then(|text| pair(text, '/'))
        .filter(|(num, den)| *num > 0.0 && *den > 0.0)
        .map_or(1.0, |(num, den)| num / den);
    // Stretched, never squeezed, so that no detail is lost.
    Some(First {
        time: (pts * num / den * 1e6).round() as i64,
        width: (width * aspect.max(1.0)).round() as u32,
        height: (height / aspect.min(1.0)).round() as u32,
    })
}

fn can_tone_map(tools: &FfmpegTools, cancel: &CancelToken) -> Result<bool, ExportError> {
    let output = tools.run_ffmpeg(&args(["-v", "error", "-filters"]), cancel)?;
    let text = String::from_utf8_lossy(&output);
    let has = |name| {
        text.lines()
            .any(|line| line.split_whitespace().nth(1) == Some(name))
    };
    Ok(has("zscale") && has("tonemap"))
}

/// When the pictures of a video appear. Times are in microseconds.
#[derive(Debug, Default)]
struct Timeline {
    /// Start of the last picture, start of the one before it, and duration of the last.
    last: Option<i64>,
    previous: Option<i64>,
    duration: Option<i64>,
    keys: Vec<i64>,
    /// Whether the file itself holds the times.
    exact_times: bool,
}

impl Timeline {
    fn read(
        tools: &FfmpegTools,
        path: &Path,
        index: u32,
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        let mut timeline = Self {
            exact_times: true,
            ..Self::default()
        };
        let packets = "packet=pts_time,duration_time,flags";
        let complete = scan(tools, path, index, packets, cancel, |line| {
            let flags = field(line, "flags");
            let time = micros(field(line, "pts_time"));
            // Pictures that the file itself cuts away can still be a place to start decoding.
            if let Some(time) = time.filter(|_| flags.contains('K')) {
                timeline.keys.push(time);
            }
            if !flags.contains('D') {
                let Some(time) = time else { return false };
                timeline.add(time, micros(field(line, "duration_time")));
            }
            true
        })?;
        if complete {
            timeline.keys.sort_unstable();
            return Ok(timeline);
        }
        // AVI and raw streams have no times. Only decoding shows which ones FFmpeg gives them.
        let mut timeline = Self::default();
        let frames = "frame=best_effort_timestamp_time";
        scan(tools, path, index, frames, cancel, |line| {
            // The last few may have none either.
            let time = micros(field(line, "best_effort_timestamp_time"));
            if let Some(time) = time.or(timeline.next()) {
                timeline.add(time, None);
            }
            true
        })?;
        Ok(timeline)
    }

    fn add(&mut self, time: i64, duration: Option<i64>) {
        if self.last.is_none_or(|last| time > last) {
            self.previous = self.last;
            self.last = Some(time);
            self.duration = duration.filter(|duration| *duration > 0);
        } else if self.last != Some(time) && self.previous.is_none_or(|previous| time > previous) {
            self.previous = Some(time);
        }
    }

    /// When the picture after the last one would come if it took as long as the one before.
    fn next(&self) -> Option<i64> {
        Some(self.last? + (self.last? - self.previous?))
    }

    /// Number of the frame at which the last picture appears, counted from the time `origin`.
    fn last_start(&self, origin: i64) -> u64 {
        let start = frame_at(self.last.unwrap_or(origin) - origin);
        start.min(self.frames(origin) - 1)
    }

    fn frames(&self, origin: i64) -> u64 {
        let end = match (self.last, self.duration) {
            (Some(last), Some(duration)) => last + duration,
            (last, _) => self.next().or(last).unwrap_or(origin),
        };
        frame_at(end - origin).max(1)
    }
}

/// First frame that shows a picture that appears at this time.
fn frame_at(time: i64) -> u64 {
    let frame = (time as f64 - TOLERANCE_US) * FPS as f64 / 1e6;
    frame.ceil().max(0.0) as u64
}

/// Passes the lines of ffprobe's report on one stream to `line` until it returns `false`, and
/// returns whether all were taken.
fn scan(
    tools: &FfmpegTools,
    path: &Path,
    index: u32,
    entries: &str,
    cancel: &CancelToken,
    mut line: impl FnMut(&str) -> bool,
) -> Result<bool, ExportError> {
    let index = index.to_string();
    let mut list = args(["-v", "error", "-select_streams", &index]).to_vec();
    list.extend(args(["-show_entries", entries, "-of", "compact=p=0", "-i"]));
    list.push(path.to_path_buf());
    let mut process = tools.read_ffprobe(&list, cancel)?;
    let mut output = BufReader::new(process.take_output());
    let mut text = String::new();
    while matches!(output.read_line(&mut text), Ok(1..)) {
        if text.contains('=') && !line(&text) {
            return Ok(false);
        }
        text.clear();
    }
    process
        .wait(Duration::ZERO)
        .map_err(|error| blame(path, error))?;
    Ok(true)
}

/// Seconds as text to microseconds.
fn micros(seconds: &str) -> Option<i64> {
    let seconds: f64 = seconds.parse().ok()?;
    Some((seconds * 1e6).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_picture_is_measured_with_square_pixels() {
        let text = "#software: Lavf\r\n#tb 0: 1/1000000\r\n#media_type 0: video\r\n\
            #dimensions 0: 720x576\r\n#sar 0: 64/45\r\n\
            0,    1466667,    1466667,    33333,   115200, 0x67be1c5a\r\n";
        let first = parse_first(text).unwrap();
        assert_eq!(
            (first.time, first.width, first.height),
            (1_466_667, 1024, 576)
        );
        let sound = "#tb 0: 1/44100\n0,       1105,       1105,       47,       94, 0xbf\n";
        assert_eq!(parse_first(sound).unwrap().time, 25_057);
        assert_eq!(parse_first("#tb 0: 1/44100\n"), None);
    }

    #[test]
    fn rounded_time_stamps_keep_their_frames() {
        // 60 FPS in whole milliseconds, as Matroska stores it.
        let mut timeline = Timeline::default();
        for frame in 0..600 {
            let time = (frame as f64 * 1000.0 / 60.0).round() as i64 * 1000;
            assert_eq!(frame_at(time), frame);
            timeline.add(time, Some(16_000));
        }
        assert_eq!((timeline.last_start(0), timeline.frames(0)), (599, 600));
    }

    #[test]
    fn the_last_picture_counts_with_its_duration() {
        let mut timeline = Timeline::default();
        // Decoding order with B frames.
        for time in [0, 120_000, 40_000, 80_000] {
            timeline.add(time, None);
        }
        assert_eq!((timeline.last_start(0), timeline.frames(0)), (8, 10));
        timeline.add(1_000_000, Some(2_000_000));
        assert_eq!((timeline.last_start(0), timeline.frames(0)), (60, 180));
        // At 120 FPS the last picture may fall between two frames.
        let mut timeline = Timeline::default();
        for time in [0, 8_333, 16_667, 25_000] {
            timeline.add(time, Some(8_333));
        }
        assert_eq!((timeline.last_start(0), timeline.frames(0)), (1, 2));
    }
}
