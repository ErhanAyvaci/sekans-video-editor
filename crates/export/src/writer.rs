use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::thread::{self, JoinHandle};

use crate::ffmpeg::stderr_tail;
use crate::{Encoder, ExportError, FfmpegTools, MediaInfo, VideoSpec, probe};

/// Streams RGBA frames to FFmpeg and produces an MP4.
///
/// The file is written as `<name>.partial.mp4` and gets its real name only in [`finish`]. A
/// partial file that already exists is left alone; a numbered name is used instead.
/// Dropping the writer before that stops FFmpeg and deletes its partial file, which is also how
/// an export is cancelled.
///
/// [`finish`]: Mp4Writer::finish
#[derive(Debug)]
pub struct Mp4Writer {
    tools: FfmpegTools,
    spec: VideoSpec,
    output: PathBuf,
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    frames: u64,
    // Dropped after `Drop::drop` has stopped FFmpeg: Windows cannot delete an open file.
    partial: PartialFile,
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
        // Checked here because FFmpeg would only report it in English after the first frames.
        File::open(&audio_wav).map_err(|source| ExportError::Audio {
            path: audio_wav.clone(),
            source,
        })?;
        refuse_existing(&output)?;
        if let Some(folder) = output.parent() {
            fs::create_dir_all(folder).map_err(|source| ExportError::Output {
                path: folder.to_path_buf(),
                source,
            })?;
        }

        let partial = PartialFile::create(&output)?;
        let args = encode_args(encoder, spec, &audio_wav, &partial.path);
        let mut child = tools.spawn_ffmpeg(&args)?;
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
            child,
            stdin,
            stderr,
            frames: 0,
            partial,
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
            return Err(self
                .wait_for_exit()
                .err()
                .unwrap_or_else(|| ExportError::ffmpeg("")));
        }
        self.frames += 1;
        Ok(())
    }

    /// Ends the video, verifies it with `ffprobe` and gives it its real name.
    pub fn finish(mut self) -> Result<EncodedVideo, ExportError> {
        self.wait_for_exit()?;
        let info = probe(&self.tools, &self.partial.path)?;
        info.check(self.spec, self.frames)?;
        // Checked again because encoding can take minutes and a rename replaces silently.
        refuse_existing(&self.output)?;
        fs::rename(&self.partial.path, &self.output).map_err(|source| ExportError::Output {
            path: self.output.clone(),
            source,
        })?;
        self.partial.owned = false;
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
            Ok(_) => Err(ExportError::ffmpeg(stderr_tail(&stderr))),
            Err(error) => Err(ExportError::ffmpeg(error.to_string())),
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
        // Killed before stdin closes, otherwise FFmpeg would start finalising the file. Both
        // calls do nothing if it has already exited.
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(self.stdin.take());
        self.collect_stderr();
    }
}

/// A file created by this writer, deleted on drop while it is still `owned`.
#[derive(Debug)]
struct PartialFile {
    path: PathBuf,
    owned: bool,
}

impl PartialFile {
    /// Creates `<name>.partial.mp4`, or `<name>.2.partial.mp4` and so on if that is taken.
    fn create(output: &Path) -> Result<Self, ExportError> {
        const MAX_ATTEMPTS: u32 = 1000;
        let mut attempt = 1;
        loop {
            let path = output.with_extension(match attempt {
                1 => "partial.mp4".to_string(),
                n => format!("{n}.partial.mp4"),
            });
            // create_new is atomic, so two writers can never get the same file.
            match File::create_new(&path) {
                Ok(_) => return Ok(Self { path, owned: true }),
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists && attempt < MAX_ATTEMPTS =>
                {
                    attempt += 1;
                }
                Err(source) => return Err(ExportError::Output { path, source }),
            }
        }
    }
}

impl Drop for PartialFile {
    fn drop(&mut self) {
        if self.owned {
            // Nothing useful can be done here if the file cannot be deleted.
            let _ = fs::remove_file(&self.path);
        }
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

    // -y is needed because the writer has already created its own empty partial file.
    push(&["-hide_banner", "-v", "error", "-nostats", "-y"]);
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
