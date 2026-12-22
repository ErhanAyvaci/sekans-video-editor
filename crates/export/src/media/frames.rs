use std::io::{BufReader, Read};
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use super::inspect::{Seek, TOLERANCE_TICKS};
use super::jpeg::next_jpeg;
use super::{FPS, MediaFile, VideoTrack, args, blame};
use crate::process::{Output, Process};
use crate::{CancelToken, ExportError, FfmpegTools};

/// Time base of the frame filter. One frame is a whole number of ticks.
const TICKS_PER_SECOND: i64 = 6_000_000;
const TICKS_PER_FRAME: i64 = TICKS_PER_SECOND / FPS as i64;
/// Frames that may be missing at the end before the file counts as damaged. The last picture is
/// repeated for them.
const FORGIVEN: u64 = FPS;

/// Reads the pictures of a video one after the other. Dropping it stops FFmpeg.
#[derive(Debug)]
pub struct FrameSource(Reader);

impl FrameSource {
    /// Starts at frame `frames.start` and ends before `frames.end` or at the end of the video.
    ///
    /// The pictures are made just small enough to cover `cover` and keep their proportions; they
    /// are never enlarged. See [`size`](Self::size).
    pub fn open(
        tools: &FfmpegTools,
        media: &MediaFile,
        frames: Range<u64>,
        cover: (u32, u32),
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        Reader::open(tools, media, frames, cover, Packing::Rgba, cancel).map(Self)
    }

    /// Width and height of the pictures.
    pub fn size(&self) -> (u32, u32) {
        self.0.size
    }

    /// Replaces `rgba` with the next picture, tightly packed RGBA8. Returns `false` at the end.
    pub fn read(&mut self, rgba: &mut Vec<u8>) -> Result<bool, ExportError> {
        self.0.read(rgba)
    }
}

/// How FFmpeg hands over the pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Packing {
    Rgba,
    Jpeg,
}

#[derive(Debug)]
pub(super) struct Reader {
    pub size: (u32, u32),
    packing: Packing,
    path: PathBuf,
    /// `None` once the last picture has been handed out.
    running: Option<(Process, BufReader<Output>)>,
    /// Number of the next picture from FFmpeg.
    next: u64,
    /// Pictures before this one are thrown away.
    from: u64,
    end: u64,
    /// From this frame on the video may end.
    last_start: u64,
    /// Copy of the newest picture, kept near the end of the video.
    newest: Vec<u8>,
}

impl Reader {
    pub fn open(
        tools: &FfmpegTools,
        media: &MediaFile,
        frames: Range<u64>,
        cover: (u32, u32),
        packing: Packing,
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        let video = media
            .video
            .as_ref()
            .ok_or_else(|| ExportError::MediaEmpty(media.path.clone()))?;
        media.check_unchanged()?;
        let size = cover_size((video.width, video.height), cover);
        let end = frames.end.min(media.frames);
        // FFmpeg gives nothing after the last picture has appeared, so it is read from there.
        let mut next = frames.start.min(video.last_start);
        if media.seek == Seek::Never {
            next = 0;
        }
        let seek = media.seek.point(media.time_of(next)).filter(|_| next > 0);
        let running = if frames.start < end {
            let args = decode_args(media, video, seek, next..end, size, packing);
            let mut process = tools.read_ffmpeg(&args, cancel)?;
            let output = BufReader::with_capacity(64 * 1024, process.take_output());
            Some((process, output))
        } else {
            None
        };
        Ok(Self {
            size,
            packing,
            path: media.path.clone(),
            running,
            next,
            from: frames.start,
            end,
            last_start: video.last_start,
            newest: Vec::new(),
        })
    }

    pub fn read(&mut self, picture: &mut Vec<u8>) -> Result<bool, ExportError> {
        while self.next < self.end {
            if self.running.is_some() && !self.receive(picture)? {
                self.finish()?;
            }
            if self.running.is_none() {
                picture.clone_from(&self.newest);
            }
            self.next += 1;
            if self.next == self.end {
                self.running = None;
            }
            if self.next > self.from {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Takes a picture from FFmpeg. Returns `false` if there are no more.
    fn receive(&mut self, picture: &mut Vec<u8>) -> Result<bool, ExportError> {
        let Some((_, output)) = &mut self.running else {
            return Ok(false);
        };
        let received = match self.packing {
            Packing::Rgba => {
                picture.resize(self.size.0 as usize * self.size.1 as usize * 4, 0);
                // An error is the end of FFmpeg, which `finish` looks into.
                output.read_exact(picture).is_ok()
            }
            Packing::Jpeg => next_jpeg(output, picture).unwrap_or(false),
        };
        if received && self.next + FORGIVEN >= self.last_start {
            self.newest.clone_from(picture);
        }
        Ok(received)
    }

    /// Finds out why FFmpeg has ended before the last frame.
    fn finish(&mut self) -> Result<(), ExportError> {
        if let Some((mut process, _)) = self.running.take() {
            process
                .wait(Duration::ZERO)
                .map_err(|error| blame(&self.path, error))?;
        }
        if self.newest.is_empty() {
            return Err(ExportError::MediaDamaged {
                path: self.path.clone(),
                seconds: self.next as f64 / FPS as f64,
            });
        }
        Ok(())
    }
}

fn decode_args(
    media: &MediaFile,
    video: &VideoTrack,
    seek: Option<i64>,
    frames: Range<u64>,
    size: (u32, u32),
    packing: Packing,
) -> Vec<PathBuf> {
    let mut list = args(["-nostdin", "-v", "error", "-copyts"]).to_vec();
    if let Some(time) = seek {
        list.extend(seek_args(time));
    }
    // A change of size or colours in the middle must not restart the filters and their clock.
    list.extend(args(["-reinit_filter", "0", "-i"]));
    list.push(media.path.clone());
    let map = format!("0:{}", video.index);
    let filters = filters(media, video, frames.start, size, packing);
    let count = (frames.end - frames.start).to_string();
    list.extend(args(["-map", &map, "-vf", &filters]));
    list.extend(args(["-fps_mode", "passthrough", "-frames:v", &count]));
    match packing {
        Packing::Rgba => list.extend(args(["-pix_fmt", "rgba", "-f", "rawvideo"])),
        Packing::Jpeg => list.extend(jpeg_args()),
    }
    list.push("pipe:1".into());
    list
}

/// Starts reading at or before a time stamp, and lets the filters see everything from there.
pub(super) fn seek_args(time: i64) -> [PathBuf; 5] {
    let seconds = format!("{:.6}", time as f64 / 1e6);
    args([
        "-noaccurate_seek",
        "-seek_timestamp",
        "1",
        "-ss",
        seconds.as_str(),
    ])
}

/// Output as a sequence of JPEG pictures.
pub(super) fn jpeg_args() -> [PathBuf; 8] {
    args([
        "-c:v", "mjpeg", "-q:v", "4", "-pix_fmt", "yuvj420p", "-f", "mjpeg",
    ])
}

/// Scaling to the colours of JPEG files.
pub(super) const JPEG_COLORS: &str = "out_color_matrix=bt601:out_range=full";

fn filters(
    media: &MediaFile,
    video: &VideoTrack,
    from: u64,
    (width, height): (u32, u32),
    packing: Packing,
) -> String {
    let mut filters = String::new();
    if video.tone_mapped {
        // White paper is at 203 nits in HDR video. Up to 60% of that stays as it is, and what is
        // brighter, up to about 1000 nits, is squeezed into the rest.
        filters += &format!(
            "zscale=w={width}:h={height}:tin={}:pin=2020:min=2020_ncl:t=linear:npl=203,\
             format=gbrpf32le,zscale=p=709,tonemap=mobius:param=0.6:desat=0:peak=5,\
             zscale=t=709:m=709:r=limited,format=yuv444p,",
            video.transfer
        );
    }
    let input = if video.assume_bt709 && !video.tone_mapped {
        ":in_color_matrix=bt709"
    } else {
        ""
    };
    let output = match packing {
        Packing::Rgba => String::new(),
        Packing::Jpeg => format!(":{JPEG_COLORS}"),
    };
    filters += &format!(
        "scale={width}:{height}:flags=bicubic+accurate_rnd+full_chroma_int{input}{output},setsar=1,"
    );
    // Output frame n is the newest picture whose time is at most n; `from` is moved to 0.
    let shift = media.origin * (TICKS_PER_SECOND / 1_000_000)
        + from as i64 * TICKS_PER_FRAME
        + TOLERANCE_TICKS;
    filters +=
        &format!("settb=1/{TICKS_PER_SECOND},setpts=PTS-({shift}),fps={FPS}:round=up:start_time=0");
    filters
}

/// Smallest size with the proportions of `size` that covers `cover`, but not above `size`.
fn cover_size(size: (u32, u32), cover: (u32, u32)) -> (u32, u32) {
    let (width, height) = (u64::from(size.0), u64::from(size.1));
    let (cover_width, cover_height) = (u64::from(cover.0.max(1)), u64::from(cover.1.max(1)));
    let scaled = |side: u64, num: u64, den: u64| ((side * num + den / 2) / den) as u32;
    if width * cover_height >= height * cover_width {
        if cover_height < height {
            return (scaled(width, cover_height, height), cover.1.max(1));
        }
    } else if cover_width < width {
        return (cover.0.max(1), scaled(height, cover_width, width));
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_cover_without_enlarging() {
        for (size, cover, expected) in [
            ((1080, 1920), (540, 960), (540, 960)),
            ((1920, 1080), (540, 960), (1707, 960)),
            ((1000, 3000), (540, 960), (540, 1620)),
            ((320, 240), (540, 960), (320, 240)),
            ((1920, 1080), (0, 0), (2, 1)),
        ] {
            assert_eq!(cover_size(size, cover), expected, "{size:?} {cover:?}");
        }
    }
}
