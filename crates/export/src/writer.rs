use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::thread::{self, JoinHandle};

use crate::ffmpeg::stderr_tail;
use crate::{Encoder, ExportError, FfmpegTools, MediaInfo, VideoSpec, probe};

/// Streams RGBA frames to FFmpeg and produces an MP4.
///
/// The file is written as `<name>.partial.mp4` and gets its real name only in [`finish`].
/// Dropping the writer before that stops FFmpeg and deletes the partial file, which is also
/// how an export is cancelled.
///
/// [`finish`]: Mp4Writer::finish
#[derive(Debug)]
pub struct Mp4Writer {
    tools: FfmpegTools,
    spec: VideoSpec,
    output: PathBuf,
    partial: PathBuf,
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    frames: u64,
    done: bool,
}

/// A finished and verified video.
#[derive(Debug, Clone, PartialEq)]
pub struct EncodedVideo {
    pub path: PathBuf,
    pub frames: u64,
    pub info: MediaInfo,
}

impl Mp4Writer {
    /// Starts FFmpeg. Creates the output folder if needed and refuses to replace a file.
    ///
    /// The WAV file should be as long as the video.
    pub fn start(
        tools: &FfmpegTools,
        encoder: Encoder,
        spec: VideoSpec,
        audio_wav: &Path,
        output: &Path,
    ) -> Result<Self, ExportError> {
        // Absolute paths cannot be mistaken for an FFmpeg option or protocol.
        let absolute = |path: &Path| {
            std::path::absolute(path).map_err(|source| ExportError::Output {
                path: path.to_path_buf(),
                source,
            })
        };
        let output = absolute(output)?;
        let audio_wav = absolute(audio_wav)?;
        refuse_existing(&output)?;
        if let Some(folder) = output.parent() {
            fs::create_dir_all(folder).map_err(|source| ExportError::Output {
                path: folder.to_path_buf(),
                source,
            })?;
        }

        let partial = output.with_extension("partial.mp4");
        let mut child = tools.spawn_ffmpeg(&encode_args(encoder, spec, &audio_wav, &partial))?;
        let stdin = child.stdin.take();
        // FFmpeg blocks once the stderr pipe is full, so it is drained the whole time.
        let stderr = child
            .stderr
            .take()
            .map(|pipe| thread::spawn(move || read_tail(pipe)));
        Ok(Self {
            tools: tools.clone(),
            spec,
            output,
            partial,
            child,
            stdin,
            stderr,
            frames: 0,
            done: false,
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
        let written = match &mut self.stdin {
            Some(stdin) => stdin.write_all(rgba).is_ok(),
            None => false,
        };
        if !written {
            // The pipe only breaks when FFmpeg has stopped; its stderr holds the real cause.
            return Err(self.wait_for_exit().err().unwrap_or(ExportError::Ffmpeg {
                stderr: String::new(),
            }));
        }
        self.frames += 1;
        Ok(())
    }

    /// Ends the video, verifies it with `ffprobe` and gives it its real name.
    pub fn finish(mut self) -> Result<EncodedVideo, ExportError> {
        self.wait_for_exit()?;
        let info = probe(&self.tools, &self.partial)?;
        info.check(self.spec, self.frames)?;
        // Checked again because encoding can take minutes and a rename replaces silently.
        refuse_existing(&self.output)?;
        fs::rename(&self.partial, &self.output).map_err(|source| ExportError::Output {
            path: self.output.clone(),
            source,
        })?;
        self.done = true;
        Ok(EncodedVideo {
            path: self.output.clone(),
            frames: self.frames,
            info,
        })
    }

    /// Closes stdin, which tells FFmpeg that the video is complete, and waits for it.
    fn wait_for_exit(&mut self) -> Result<(), ExportError> {
        drop(self.stdin.take());
        let status = self.child.wait();
        let stderr = self.collect_stderr();
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err(ExportError::Ffmpeg {
                stderr: stderr_tail(&stderr),
            }),
            Err(error) => Err(ExportError::Ffmpeg {
                stderr: error.to_string(),
            }),
        }
    }

    fn collect_stderr(&mut self) -> Vec<u8> {
        self.stderr
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        // Killed before stdin closes, otherwise FFmpeg would start finalising the file. Windows
        // cannot delete the file while the process is alive. Nothing useful can be done if a
        // step fails here.
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(self.stdin.take());
        self.collect_stderr();
        let _ = fs::remove_file(&self.partial);
    }
}

fn refuse_existing(path: &Path) -> Result<(), ExportError> {
    if path.exists() {
        Err(ExportError::OutputExists(path.to_path_buf()))
    } else {
        Ok(())
    }
}

/// Reads to the end but keeps only recent output, so a long export cannot fill memory.
fn read_tail(pipe: impl Read) -> Vec<u8> {
    const LIMIT: usize = 64 * 1024;
    let mut reader = BufReader::new(pipe);
    let mut kept = Vec::new();
    while let Ok(chunk) = reader.fill_buf() {
        if chunk.is_empty() {
            break;
        }
        kept.extend_from_slice(chunk);
        let read = chunk.len();
        reader.consume(read);
        if kept.len() > 2 * LIMIT {
            kept.drain(..kept.len() - LIMIT);
        }
    }
    kept
}

fn encode_args(encoder: Encoder, spec: VideoSpec, audio_wav: &Path, output: &Path) -> Vec<PathBuf> {
    let size = format!("{}x{}", spec.width, spec.height);
    let fps = spec.fps.to_string();
    let mut args: Vec<PathBuf> = Vec::new();
    let mut push = |items: &[&str]| args.extend(items.iter().map(PathBuf::from));

    // -y only ever applies to a leftover partial file.
    push(&["-hide_banner", "-v", "warning", "-nostats", "-y"]);
    push(&["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size]);
    push(&["-r", &fps, "-i", "pipe:0", "-i"]);
    args.push(audio_wav.to_path_buf());
    args.extend(["-map", "0:v:0", "-map", "1:a:0"].map(PathBuf::from));
    args.extend(encoder.video_args().into_iter().map(PathBuf::from));
    args.extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(PathBuf::from));
    args.push(output.to_path_buf());
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_with_spaces_stay_single_arguments() {
        let wav = Path::new("C:/Geçici Ses/ses dosyası.wav");
        let mp4 = Path::new("C:/Çıktı Klasörü/ilk video.partial.mp4");
        let args = encode_args(Encoder::H264Amf, VideoSpec::SHORTS, wav, mp4);
        assert!(args.iter().any(|arg| arg == wav));
        assert_eq!(args.last().unwrap(), mp4);
        assert!(args.iter().any(|arg| arg == Path::new("1080x1920")));
    }

    #[test]
    fn stderr_is_drained_but_bounded() {
        let mut noise = vec![b'x'; 1_000_000];
        noise.extend_from_slice(b"\nson hata");
        let kept = read_tail(noise.as_slice());
        assert!(kept.len() <= 128 * 1024);
        assert!(kept.ends_with(b"son hata"));
    }
}
