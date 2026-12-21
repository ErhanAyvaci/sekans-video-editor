use std::collections::HashMap;
use std::path::Path;

use crate::{CancelToken, ExportError, FfmpegTools, VideoSpec};

/// Properties of a media file as reported by `ffprobe`.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub video_codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_frames: u64,
    /// Video stream length in seconds.
    pub video_duration: f64,
    pub color_range: String,
    pub color_space: String,
    pub color_transfer: String,
    pub color_primaries: String,
    pub audio: Option<AudioInfo>,
}

/// Properties of the first audio stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// Audio stream length in seconds.
    pub duration: f64,
}

/// Reads the properties of a media file.
pub fn probe(
    tools: &FfmpegTools,
    path: &Path,
    cancel: &CancelToken,
) -> Result<MediaInfo, ExportError> {
    let args = [
        "-v".into(),
        "error".into(),
        "-show_streams".into(),
        "-of".into(),
        "default".into(),
        path.to_path_buf(),
    ];
    let output = tools.run_ffprobe(&args, cancel)?;
    parse(&String::from_utf8_lossy(&output))
        .ok_or_else(|| ExportError::InvalidOutput("video akışı okunamadı".into()))
}

impl MediaInfo {
    /// Checks that the file is what `Mp4Writer` was asked to produce.
    pub(crate) fn check(&self, spec: VideoSpec, frames: u64) -> Result<(), ExportError> {
        // AAC works in blocks of 1024 samples, so the audio may miss the exact length slightly.
        const AUDIO_TOLERANCE: f64 = 0.1;
        let fps = f64::from(spec.fps);
        let duration = frames as f64 / fps;
        let mut problems = Vec::new();
        let mut expect = |ok: bool, name: &str, actual: String| {
            if !ok {
                problems.push(format!("{name} {actual}"));
            }
        };

        expect(
            self.video_codec == "h264",
            "video kodeği",
            self.video_codec.clone(),
        );
        expect(
            (self.width, self.height) == (spec.width, spec.height),
            "boyut",
            format!("{}x{}", self.width, self.height),
        );
        expect((self.fps - fps).abs() < 0.01, "FPS", self.fps.to_string());
        expect(
            self.video_frames == frames,
            "kare sayısı",
            format!("{} (beklenen {frames})", self.video_frames),
        );
        expect(
            (self.video_duration - duration).abs() < 0.5 / fps,
            "video süresi",
            format!("{} s (beklenen {duration} s)", self.video_duration),
        );
        let colors = [
            &self.color_range,
            &self.color_space,
            &self.color_transfer,
            &self.color_primaries,
        ];
        expect(
            colors == ["tv", "bt709", "bt709", "bt709"],
            "renk etiketleri",
            format!("{colors:?}"),
        );
        match &self.audio {
            None => expect(false, "ses", "yok".into()),
            Some(audio) => {
                expect(audio.codec == "aac", "ses kodeği", audio.codec.clone());
                expect(
                    (audio.duration - duration).abs() < AUDIO_TOLERANCE,
                    "ses süresi",
                    format!("{} s (beklenen {duration} s)", audio.duration),
                );
            }
        }

        if problems.is_empty() {
            Ok(())
        } else {
            Err(ExportError::InvalidOutput(problems.join(", ")))
        }
    }
}

/// Parses the `[STREAM]` sections of ffprobe's default output.
fn parse(text: &str) -> Option<MediaInfo> {
    let mut streams: Vec<HashMap<&str, &str>> = Vec::new();
    for line in text.lines() {
        if line == "[STREAM]" {
            streams.push(HashMap::new());
        } else if let (Some(stream), Some((key, value))) =
            (streams.last_mut(), line.split_once('='))
        {
            stream.insert(key, value);
        }
    }
    let first = |kind: &str| {
        streams
            .iter()
            .find(|stream| stream.get("codec_type") == Some(&kind))
    };

    let video = first("video")?;
    let text_of = |key: &str| video.get(key).copied().unwrap_or("unknown").to_string();
    let (num, den) = video.get("avg_frame_rate")?.split_once('/')?;
    let audio = match first("audio") {
        None => None,
        Some(audio) => Some(AudioInfo {
            codec: audio.get("codec_name")?.to_string(),
            sample_rate: audio.get("sample_rate")?.parse().ok()?,
            channels: audio.get("channels")?.parse().ok()?,
            duration: audio.get("duration")?.parse().ok()?,
        }),
    };
    Some(MediaInfo {
        video_codec: text_of("codec_name"),
        width: video.get("width")?.parse().ok()?,
        height: video.get("height")?.parse().ok()?,
        fps: num.parse::<f64>().ok()? / den.parse::<f64>().ok()?,
        video_frames: video.get("nb_frames")?.parse().ok()?,
        video_duration: video.get("duration")?.parse().ok()?,
        color_range: text_of("color_range"),
        color_space: text_of("color_space"),
        color_transfer: text_of("color_transfer"),
        color_primaries: text_of("color_primaries"),
        audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[STREAM]\r\ncodec_name=h264\r\ncodec_type=video\r\nwidth=1080\r\n\
        height=1920\r\ncolor_range=tv\r\ncolor_space=bt709\r\ncolor_transfer=bt709\r\n\
        color_primaries=bt709\r\navg_frame_rate=60/1\r\nduration=2.000000\r\nnb_frames=120\r\n\
        [/STREAM]\r\n[STREAM]\r\ncodec_name=aac\r\ncodec_type=audio\r\nsample_rate=48000\r\n\
        channels=2\r\navg_frame_rate=0/0\r\nduration=2.000000\r\n[/STREAM]\r\n";

    #[test]
    fn parses_and_accepts_the_expected_file() {
        let info = parse(SAMPLE).unwrap();
        assert_eq!((info.width, info.height, info.fps), (1080, 1920, 60.0));
        assert_eq!(info.audio.as_ref().unwrap().sample_rate, 48_000);
        info.check(VideoSpec::SHORTS, 120).unwrap();
    }

    #[test]
    fn check_names_each_mismatch() {
        let text = SAMPLE.replace("color_transfer=bt709", "color_transfer=unknown");
        let message = parse(&text)
            .unwrap()
            .check(VideoSpec::SHORTS, 119)
            .unwrap_err()
            .to_string();
        assert!(message.contains("kare sayısı 120 (beklenen 119)"));
        assert!(message.contains("renk etiketleri"));
        assert!(!message.contains("boyut"));
    }

    #[test]
    fn rejects_output_without_video() {
        assert_eq!(parse(""), None);
    }
}
