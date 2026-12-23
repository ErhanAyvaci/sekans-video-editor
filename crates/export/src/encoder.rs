use std::fmt;

use crate::{CancelToken, ExportError, FfmpegTools, VideoSpec};

/// H.264 encoders in order of preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    /// AMD hardware encoder.
    H264Amf,
    /// Software encoder.
    Libx264,
}

impl Encoder {
    pub const PREFERENCE: [Self; 2] = [Self::H264Amf, Self::Libx264];

    /// Encoder name as FFmpeg knows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::H264Amf => "h264_amf",
            Self::Libx264 => "libx264",
        }
    }

    /// Filter, codec and colour arguments that turn RGBA input into tagged BT.709 H.264.
    pub(crate) fn video_args(self) -> Vec<String> {
        let (pixel_format, codec): (&str, &[&str]) = match self {
            // The low qp_i keeps the renderer's fine grain in the key frames, and the frames
            // between them copy it. Without the grain dark gradients turn into visible bands.
            // VBAQ does not work with cqp; turning it off avoids a warning on every run.
            // Without forced_idr no player could start at the key frames that are asked for.
            Self::H264Amf => (
                "nv12",
                &[
                    "-quality",
                    "quality",
                    "-rc",
                    "cqp",
                    "-qp_i",
                    "8",
                    "-qp_p",
                    "20",
                    "-vbaq",
                    "0",
                    "-forced_idr",
                    "1",
                ],
            ),
            Self::Libx264 => ("yuv420p", &["-preset", "medium", "-crf", "18"]),
        };
        // FFmpeg takes the colour tags from the filtered frames, so the output options alone
        // leave transfer and primaries "unknown". setparams fills them in without converting.
        let filter = format!(
            "scale=out_color_matrix=bt709:out_range=tv,format={pixel_format},\
             setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709"
        );
        let mut args = vec!["-vf".into(), filter, "-c:v".into(), self.name().into()];
        args.extend(codec.iter().map(ToString::to_string));
        args
    }
}

/// An encoder that failed its trial. `reason` is FFmpeg's own text, for logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    pub encoder: Encoder,
    pub reason: String,
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bu bilgisayarda çalışmadı.", self.encoder.name())
    }
}

/// The selected encoder and those tried before it. `Display` explains the choice in Turkish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderChoice {
    pub encoder: Encoder,
    pub rejected: Vec<Rejected>,
}

impl fmt::Display for EncoderChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} seçildi, deneme kodlaması başarılı.",
            self.encoder.name()
        )?;
        for item in &self.rejected {
            write!(f, " {item}")?;
        }
        Ok(())
    }
}

/// Picks the first encoder that passes a short trial encode at the real video size.
pub fn select_encoder(
    tools: &FfmpegTools,
    spec: VideoSpec,
    cancel: &CancelToken,
) -> Result<EncoderChoice, ExportError> {
    select_with(|encoder| try_encoder(tools, encoder, spec, cancel))
}

/// Encodes a few blank frames and discards the result.
pub fn try_encoder(
    tools: &FfmpegTools,
    encoder: Encoder,
    spec: VideoSpec,
    cancel: &CancelToken,
) -> Result<(), ExportError> {
    let VideoSpec { width, height, fps } = spec;
    let source = format!("color=c=black:s={width}x{height}:r={fps},format=rgba");
    let mut args: Vec<String> = ["-hide_banner", "-v", "error", "-f", "lavfi", "-i"]
        .map(String::from)
        .to_vec();
    args.push(source);
    args.extend(["-frames:v", "10"].map(String::from));
    args.extend(encoder.video_args());
    args.extend(["-f", "null", "-"].map(String::from));
    let args: Vec<_> = args.into_iter().map(Into::into).collect();
    tools.run_ffmpeg(&args, cancel).map(drop)
}

fn select_with(
    mut trial: impl FnMut(Encoder) -> Result<(), ExportError>,
) -> Result<EncoderChoice, ExportError> {
    let mut rejected = Vec::new();
    for encoder in Encoder::PREFERENCE {
        match trial(encoder) {
            Ok(()) => return Ok(EncoderChoice { encoder, rejected }),
            Err(ExportError::Ffmpeg { stderr, .. }) => rejected.push(Rejected {
                encoder,
                reason: stderr,
            }),
            // A driver that hangs is as useless as one that fails.
            Err(error @ ExportError::Stalled { .. }) => rejected.push(Rejected {
                encoder,
                reason: error.to_string(),
            }),
            // A missing or broken FFmpeg says nothing about the encoder.
            Err(other) => return Err(other),
        }
    }
    Err(ExportError::NoEncoder(rejected))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure() -> ExportError {
        ExportError::ffmpeg("sürücü yok")
    }

    #[test]
    fn prefers_amf_when_it_works() {
        let choice = select_with(|_| Ok(())).unwrap();
        assert_eq!(choice.encoder, Encoder::H264Amf);
        assert!(choice.rejected.is_empty());
    }

    #[test]
    fn falls_back_to_x264_and_reports_why() {
        let choice = select_with(|encoder| match encoder {
            Encoder::H264Amf => Err(failure()),
            Encoder::Libx264 => Ok(()),
        })
        .unwrap();
        assert_eq!(choice.encoder, Encoder::Libx264);
        let message = choice.to_string();
        assert!(message.contains("libx264 seçildi"), "{message}");
        assert!(message.contains("h264_amf bu bilgisayarda çalışmadı"));
        assert_eq!(choice.rejected[0].reason, "sürücü yok");
    }

    #[test]
    fn reports_every_failure_when_nothing_works() {
        let error = select_with(|_| Err(failure())).unwrap_err();
        assert!(matches!(error, ExportError::NoEncoder(ref r) if r.len() == 2));
    }
}
