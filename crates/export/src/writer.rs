use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::Process;
use crate::{
    CancelToken, Encoder, ExportError, FfmpegTools, MediaInfo, OutputFiles, PublishedFiles,
    ScreenText, VideoSpec, probe, script_text,
};

/// Streams RGBA frames to FFmpeg and produces an MP4 with its JSON and script files.
///
/// The files get their real names only in [`finish`](Self::finish). Dropping the writer before
/// that stops FFmpeg and deletes everything it made. After an error the writer is of no use.
#[derive(Debug)]
pub struct Mp4Writer {
    tools: FfmpegTools,
    spec: VideoSpec,
    cancel: CancelToken,
    frames: u64,
    // Fields are dropped in order and Windows cannot delete an open file, so FFmpeg is stopped
    // before `output` deletes its files.
    process: Process,
    output: OutputFiles,
}

/// A finished and verified video.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportedVideo {
    pub files: PublishedFiles,
    pub frames: u64,
    pub info: MediaInfo,
    /// Content of the script file.
    pub script: String,
}

impl Mp4Writer {
    /// Starts FFmpeg. The sound must already be in [`OutputFiles::wav_path`] and should be as
    /// long as the video.
    pub fn start(
        tools: &FfmpegTools,
        encoder: Encoder,
        spec: VideoSpec,
        output: OutputFiles,
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        Self::start_with_keyframes(tools, encoder, spec, output, &[], cancel)
    }

    /// `keyframes` are seconds of the video at which the picture is encoded afresh, in addition
    /// to the regular key frames every few seconds.
    pub(crate) fn start_with_keyframes(
        tools: &FfmpegTools,
        encoder: Encoder,
        spec: VideoSpec,
        output: OutputFiles,
        keyframes: &[f64],
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        // Checked here because FFmpeg would only report it in English after the first frames.
        File::open(output.wav_path()).map_err(|source| ExportError::Audio {
            path: output.wav_path().to_path_buf(),
            source,
        })?;
        let (wav, mp4) = (output.wav_path(), output.video_path());
        let args = encode_args(encoder, spec, keyframes, wav, mp4);
        Ok(Self {
            tools: tools.clone(),
            spec,
            cancel: cancel.clone(),
            frames: 0,
            process: tools.stream_ffmpeg(&args, cancel)?,
            output,
        })
    }

    /// Sends one tightly packed, top-down RGBA8 frame. Blocks while FFmpeg is busy.
    pub fn write_frame(&mut self, rgba: &[u8]) -> Result<(), ExportError> {
        let expected = self.spec.frame_len();
        if rgba.len() != expected {
            return Err(ExportError::FrameSize {
                expected,
                actual: rgba.len(),
            });
        }
        if !self.process.write(rgba) {
            // The pipe only breaks when FFmpeg has stopped; its end holds the real cause.
            return Err(self
                .process
                .wait(Duration::ZERO)
                .err()
                .unwrap_or_else(|| ExportError::ffmpeg("")));
        }
        self.frames += 1;
        Ok(())
    }

    /// Ends the video, verifies it with `ffprobe` and publishes it together with `json`, the
    /// settings that reproduce it, and the script made from `texts`.
    pub fn finish(self, json: &str, texts: &[ScreenText]) -> Result<ExportedVideo, ExportError> {
        self.finish_with(json, |duration| script_text(texts, duration))
    }

    /// `script` gets the length of the video in seconds.
    pub(crate) fn finish_with(
        mut self,
        json: &str,
        script: impl FnOnce(f64) -> String,
    ) -> Result<ExportedVideo, ExportError> {
        self.process.wait(self.rewrite_time())?;
        let info = probe(&self.tools, self.output.video_path(), &self.cancel)?;
        info.check(self.spec, self.frames)?;
        let script = script(self.frames as f64 / f64::from(self.spec.fps));
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        Ok(ExportedVideo {
            files: self.output.publish(json, &script)?,
            frames: self.frames,
            info,
            script,
        })
    }

    /// For `+faststart` FFmpeg moves the whole file at the end without reporting progress. This
    /// allows for a slow USB disk with one megabyte per second.
    fn rewrite_time(&self) -> Duration {
        let bytes = fs::metadata(self.output.video_path()).map_or(0, |data| data.len());
        Duration::from_millis(bytes / 1000)
    }
}

fn encode_args(
    encoder: Encoder,
    spec: VideoSpec,
    keyframes: &[f64],
    audio_wav: &Path,
    output: &Path,
) -> Vec<PathBuf> {
    let size = format!("{}x{}", spec.width, spec.height);
    let fps = spec.fps.to_string();
    let mut args: Vec<PathBuf> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(PathBuf::from));

    // -y is needed because the empty output file already exists as the reservation.
    push(&["-hide_banner", "-v", "error", "-nostats", "-y"]);
    push(&["-progress", "pipe:1"]);
    push(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size]);
    push(&["-r", &fps, "-i", "pipe:0", "-i"]);
    args.push(audio_wav.to_path_buf());
    args.extend(["-map", "0:v:0", "-map", "1:a:0"].map(PathBuf::from));
    args.extend(encoder.video_args().into_iter().map(PathBuf::from));
    if !keyframes.is_empty() {
        let times: Vec<String> = keyframes.iter().map(|time| format!("{time:.6}")).collect();
        args.extend(["-force_key_frames".into(), times.join(",").into()]);
    }
    args.extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(PathBuf::from));
    args.push(output.to_path_buf());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_spaces_and_times_stay_single_arguments() {
        let wav = Path::new("C:/Geçici Ses/ses dosyası.wav");
        let mp4 = Path::new("C:/Çıktı Klasörü/ilk video.partial.mp4");
        let args = encode_args(Encoder::H264Amf, VideoSpec::SHORTS, &[1.0, 2.5], wav, mp4);
        assert!(args.iter().any(|arg| arg == wav));
        assert_eq!(args.last().unwrap(), mp4);
        for text in ["1080x1920", "1.000000,2.500000"] {
            assert!(args.iter().any(|arg| arg == Path::new(text)));
        }
    }
}
