use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use sekans_audio::{Frame, Score, mix};
use sekans_config::ProjectConfig;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::cache::{ProxySource, file_path, media_key, partial_path};
use super::frames::{JPEG_COLORS, Packing, Reader, jpeg_args};
use super::inspect::Stamp;
use super::jpeg::next_jpeg;
use super::{FPS, MediaFile, SAMPLES_PER_FRAME, SoundSource, args};
use crate::draw::{DrawnSound, draw_with_sound};
use crate::export::panic_text;
use crate::output::retry;
use crate::{CancelToken, ExportError, FfmpegTools, VideoSpec};

/// Pictures of a proxy are as small as possible while they cover this size.
const COVER: (u32, u32) = (540, 960);
/// Bytes of one stereo sample in the file.
const SAMPLE_BYTES: u64 = 4;
/// Bytes of one [`Picture`] in the file.
const PICTURE_BYTES: u64 = 12;

/// A small copy of a video or a simulation in which every frame can be read at once.
///
/// It is one file: the pictures as JPEG, the sound as 16-bit stereo, the place of every picture
/// and at the very end a table of contents. Equal pictures in a row are stored once.
#[derive(Debug)]
pub struct Proxy {
    path: PathBuf,
    file: File,
    trailer: Trailer,
    pictures: Vec<Picture>,
    buffer: Vec<u8>,
}

/// Place of a JPEG picture in the file.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Picture {
    offset: u64,
    bytes: u32,
}

/// Called with the number of finished frames and the length of the video. The length of a
/// simulation is not known before its end.
type Progress<'a> = &'a mut (dyn FnMut(u64, Option<u64>) + Send);

impl Proxy {
    /// Opens the proxy of `source` in `folder`, or makes it if there is none. The folder is
    /// created if needed.
    ///
    /// Blocks until the proxy is ready. After an error or when cancelled no file and no FFmpeg
    /// process is left. A sound file gives a proxy without pictures.
    pub fn create(
        tools: &FfmpegTools,
        source: ProxySource,
        folder: &Path,
        cancel: &CancelToken,
        progress: Progress,
    ) -> Result<Self, ExportError> {
        if let Some(proxy) = Self::find(source, folder)? {
            return Ok(proxy);
        }
        fs::create_dir_all(folder).map_err(|source| proxy_error(folder, source))?;
        let key = source.key()?;
        let mut writer = Writer::create(folder, &key)?;
        match source {
            ProxySource::Media(media) => copy_media(tools, media, &mut writer, cancel, progress)?,
            // The graphics library may panic, as in `export_video`.
            ProxySource::Simulation(config) => catch_unwind(AssertUnwindSafe(|| {
                copy_simulation(tools, config, &mut writer, cancel, progress)
            }))
            .unwrap_or_else(|panic| Err(ExportError::Crashed(panic_text(&*panic))))?,
        }
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        let path = file_path(folder, &key);
        writer.publish(&path, &key)?;
        Self::open(&path)
    }

    /// Opens the proxy of `source` if `folder` has it, and marks it as used for
    /// [`prune_proxies`](super::prune_proxies).
    pub fn find(source: ProxySource, folder: &Path) -> Result<Option<Self>, ExportError> {
        Ok(Self::find_key(&source.key()?, folder))
    }

    /// [`find`](Self::find) for a video or sound file that was not inspected, which takes seconds.
    /// Fails if the file is not there.
    pub fn find_file(path: &Path, folder: &Path) -> Result<Option<Self>, ExportError> {
        let path = std::path::absolute(path).map_err(|source| ExportError::MediaOpen {
            path: path.to_path_buf(),
            source,
        })?;
        let stamp = Stamp::of(&path)?;
        // Only an inspection tells which of them it would be. The better one comes first.
        let mut keys = [true, false]
            .map(|mapped| media_key(&path, &stamp, mapped))
            .into_iter();
        Ok(keys.find_map(|key| Self::find_key(&key, folder)))
    }

    fn find_key(key: &str, folder: &Path) -> Option<Self> {
        let path = file_path(folder, key);
        let Ok(mut proxy) = Self::open(&path) else {
            return None;
        };
        if proxy.read_key().ok().as_deref() != Some(key.as_bytes()) {
            return None;
        }
        // Only the order of deletion depends on this.
        let _ = File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()));
        Some(proxy)
    }

    pub fn open(path: &Path) -> Result<Self, ExportError> {
        let failed = |source: io::Error| {
            if source.kind() == io::ErrorKind::UnexpectedEof {
                ExportError::ProxyInvalid(path.to_path_buf())
            } else {
                proxy_error(path, source)
            }
        };
        let mut file = File::open(path).map_err(failed)?;
        let length = file.metadata().map_err(failed)?.len();
        let start = length.checked_sub(Trailer::BYTES as u64);
        let start = start.ok_or_else(|| failed(io::ErrorKind::UnexpectedEof.into()))?;
        let mut bytes = [0; Trailer::BYTES];
        file.seek(SeekFrom::Start(start)).map_err(failed)?;
        file.read_exact(&mut bytes).map_err(failed)?;
        let trailer = Trailer::from_bytes(&bytes)
            .filter(|trailer| trailer.end() == Some(length))
            .ok_or_else(|| ExportError::ProxyInvalid(path.to_path_buf()))?;

        file.seek(SeekFrom::Start(trailer.index_at))
            .map_err(failed)?;
        let mut index = vec![0; (trailer.pictures * PICTURE_BYTES) as usize];
        file.read_exact(&mut index).map_err(failed)?;
        let pictures: Vec<_> = index
            .as_chunks::<{ PICTURE_BYTES as usize }>()
            .0
            .iter()
            .map(|bytes| Picture {
                offset: u64_at(bytes, 0),
                bytes: u32_at(bytes, 8),
            })
            .collect();
        let inside = |picture: &Picture| {
            picture.offset.checked_add(picture.bytes.into()) <= Some(trailer.sound_at)
        };
        if !pictures.iter().all(inside) {
            return Err(ExportError::ProxyInvalid(path.to_path_buf()));
        }
        Ok(Self {
            path: path.to_path_buf(),
            file,
            trailer,
            pictures,
            buffer: Vec::new(),
        })
    }

    /// The file, for the `keep` list of [`prune_proxies`](super::prune_proxies).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The same number as in the source.
    pub fn frame_count(&self) -> u64 {
        self.trailer.frames
    }

    /// Width and height of the pictures. Zero for a sound file.
    pub fn size(&self) -> (u32, u32) {
        (self.trailer.width, self.trailer.height)
    }

    /// Replaces `rgba` with frame `n`, tightly packed RGBA8. After the end the last frame stays.
    pub fn read_frame(&mut self, n: u64, rgba: &mut Vec<u8>) -> Result<(), ExportError> {
        let last = self.pictures.len().saturating_sub(1);
        let index = usize::try_from(n).map_or(last, |n| n.min(last));
        let picture = *self
            .pictures
            .get(index)
            .ok_or_else(|| ExportError::MediaEmpty(self.path.clone()))?;
        self.buffer.resize(picture.bytes as usize, 0);
        read_at(&mut self.file, picture.offset, &mut self.buffer)
            .map_err(|source| proxy_error(&self.path, source))?;

        let options = DecoderOptions::new_fast().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&self.buffer), options);
        let (width, height) = self.size();
        rgba.resize(width as usize * height as usize * 4, 0);
        let decoded = decoder.decode_headers().is_ok()
            && decoder.output_buffer_size() == Some(rgba.len())
            && decoder.decode_into(rgba).is_ok();
        if decoded {
            Ok(())
        } else {
            Err(ExportError::ProxyInvalid(self.path.clone()))
        }
    }

    /// Whether [`read_sound`](Self::read_sound) gives anything but silence.
    pub fn has_sound(&self) -> bool {
        self.trailer.samples > 0
    }

    /// Fills `sound` with 48 kHz stereo from sample `from` on, [`SAMPLES_PER_FRAME`] per frame.
    /// It is silent after the end.
    pub fn read_sound(&mut self, from: u64, sound: &mut [Frame]) -> Result<(), ExportError> {
        let left = self.trailer.samples.saturating_sub(from);
        let count = usize::try_from(left).map_or(sound.len(), |left| left.min(sound.len()));
        let (heard, silent) = sound.split_at_mut(count);
        silent.fill([0.0; 2]);
        if count == 0 {
            return Ok(());
        }
        self.buffer.resize(count * SAMPLE_BYTES as usize, 0);
        let offset = self.trailer.sound_at + from * SAMPLE_BYTES;
        read_at(&mut self.file, offset, &mut self.buffer)
            .map_err(|source| proxy_error(&self.path, source))?;
        let values = self.buffer.as_chunks::<2>().0;
        for (sample, bytes) in heard.as_flattened_mut().iter_mut().zip(values) {
            *sample = f32::from(i16::from_le_bytes(*bytes)) / f32::from(i16::MAX);
        }
        Ok(())
    }

    fn read_key(&mut self) -> io::Result<Vec<u8>> {
        let mut key = vec![0; self.trailer.key_bytes as usize];
        read_at(&mut self.file, self.trailer.key_at(), &mut key)?;
        Ok(key)
    }
}

fn read_at(file: &mut File, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(bytes)
}

fn copy_media(
    tools: &FfmpegTools,
    media: &MediaFile,
    writer: &mut Writer,
    cancel: &CancelToken,
    progress: Progress,
) -> Result<(), ExportError> {
    let total = Some(media.frames);
    writer.trailer.frames = media.frames;
    progress(0, total);
    if media.video.is_some() {
        let all = 0..media.frames;
        let mut pictures = Reader::open(tools, media, all, COVER, Packing::Jpeg, cancel)?;
        writer.set_size(pictures.size);
        let mut jpeg = Vec::new();
        while pictures.read(&mut jpeg)? {
            writer.add_picture(&jpeg)?;
            progress(writer.pictures.len() as u64, total);
        }
    }
    writer.start_sound();
    if media.has_sound {
        let mut source = SoundSource::open(tools, media, 0, media.frames, 100, cancel)?;
        let mut sound = vec![[0.0; 2]; SAMPLES_PER_FRAME * FPS as usize];
        loop {
            match source.read(&mut sound)? {
                0 => break,
                count => writer.add_sound(&sound[..count])?,
            }
        }
    }
    progress(media.frames, total);
    // Otherwise the key would promise the content of another file.
    media.check_unchanged()
}

/// Draws the video once. FFmpeg makes the small pictures, and a second thread stores them.
fn copy_simulation(
    tools: &FfmpegTools,
    config: &ProjectConfig,
    writer: &mut Writer,
    cancel: &CancelToken,
    progress: Progress,
) -> Result<(), ExportError> {
    writer.set_size(COVER);
    progress(0, None);
    let (frames, sound) = thread::scope(|scope| {
        let mut process = tools.filter_ffmpeg(&shrink_args(VideoSpec::SHORTS), cancel)?;
        let mut output = BufReader::new(process.take_output());
        let writer = &mut *writer;
        let storing = scope.spawn(move || store(&mut output, writer, progress));
        let drawn = draw_with_sound(config, cancel, |rgba| {
            if process.write(rgba) {
                Ok(())
            } else {
                Err(ExportError::ffmpeg(""))
            }
        });
        // Also after a failed drawing: if FFmpeg was the reason, it is found here.
        let ended = match &drawn {
            Ok(_) | Err(ExportError::Ffmpeg { .. }) => process.wait(Duration::ZERO).map(drop),
            Err(_) => Ok(()),
        };
        drop(process);
        let stored = storing.join().unwrap_or_else(|panic| resume_unwind(panic));
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        // Without the storing thread FFmpeg fails, and without FFmpeg the drawing.
        stored?;
        ended?;
        drawn
    })?;
    let stored = writer.pictures.len() as u64;
    if stored != frames {
        return Err(ExportError::FrameCount {
            expected: frames,
            actual: stored,
        });
    }
    writer.trailer.frames = frames;
    writer.start_sound();
    let DrawnSound { events, duration } = sound;
    let score = Score::from_events(&events, duration);
    writer.add_sound(&mix(&config.sound, &score).map_err(ExportError::Sound)?)
}

fn store(
    input: &mut impl BufRead,
    writer: &mut Writer,
    progress: Progress,
) -> Result<(), ExportError> {
    let mut jpeg = Vec::new();
    while next_jpeg(input, &mut jpeg).unwrap_or(false) {
        writer.add_picture(&jpeg)?;
        progress(writer.pictures.len() as u64, None);
    }
    Ok(())
}

fn shrink_args(spec: VideoSpec) -> Vec<PathBuf> {
    let size = format!("{}x{}", spec.width, spec.height);
    let (rate, (width, height)) = (spec.fps.to_string(), COVER);
    let filter = format!("scale={width}:{height}:flags=area+accurate_rnd:{JPEG_COLORS}");
    let mut list = args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba"]).to_vec();
    list.extend(args(["-s", &size, "-r", &rate, "-i", "pipe:0"]));
    list.extend(args(["-vf", &filter, "-fps_mode", "passthrough"]));
    list.extend(jpeg_args());
    list.push("pipe:1".into());
    list
}

/// A proxy that is not complete yet. Dropping it deletes the file.
#[derive(Debug)]
struct Writer {
    path: PathBuf,
    /// `None` once the file is complete.
    file: Option<BufWriter<File>>,
    written: u64,
    trailer: Trailer,
    pictures: Vec<Picture>,
    newest: Vec<u8>,
}

impl Writer {
    fn create(folder: &Path, key: &str) -> Result<Self, ExportError> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = partial_path(folder, key, NEXT.fetch_add(1, Ordering::Relaxed));
        let file = File::create(&path).map_err(|source| proxy_error(&path, source))?;
        Ok(Self {
            path,
            file: Some(BufWriter::with_capacity(1024 * 1024, file)),
            written: 0,
            trailer: Trailer::default(),
            pictures: Vec::new(),
            newest: Vec::new(),
        })
    }

    fn set_size(&mut self, (width, height): (u32, u32)) {
        (self.trailer.width, self.trailer.height) = (width, height);
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), ExportError> {
        let file = self.file.as_mut().expect("the file is still open");
        file.write_all(bytes)
            .map_err(|source| proxy_error(&self.path, source))?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn add_picture(&mut self, jpeg: &[u8]) -> Result<(), ExportError> {
        if let Some(&same) = self.pictures.last().filter(|_| self.newest == jpeg) {
            self.pictures.push(same);
            return Ok(());
        }
        self.pictures.push(Picture {
            offset: self.written,
            bytes: jpeg.len() as u32,
        });
        self.newest.clear();
        self.newest.extend_from_slice(jpeg);
        self.write(jpeg)
    }

    fn start_sound(&mut self) {
        self.trailer.sound_at = self.written;
    }

    /// Rounds like `write_wav`, so that a simulation sounds exactly like its video.
    fn add_sound(&mut self, sound: &[Frame]) -> Result<(), ExportError> {
        let bytes: Vec<u8> = sound
            .as_flattened()
            .iter()
            .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16)
            .flat_map(i16::to_le_bytes)
            .collect();
        self.trailer.samples += sound.len() as u64;
        self.write(&bytes)
    }

    /// Completes the file and gives it its name.
    fn publish(mut self, path: &Path, key: &str) -> Result<(), ExportError> {
        self.trailer.index_at = self.written;
        self.trailer.pictures = self.pictures.len() as u64;
        self.trailer.key_bytes = key.len() as u32;
        let mut end = Vec::new();
        for picture in &self.pictures {
            end.extend(picture.offset.to_le_bytes());
            end.extend(picture.bytes.to_le_bytes());
        }
        end.extend(key.as_bytes());
        end.extend(self.trailer.to_bytes());
        self.write(&end)?;

        let failed = |source| proxy_error(path, source);
        let file = self.file.take().expect("the file is still open");
        let file = file.into_inner().map_err(|error| failed(error.into()))?;
        // Otherwise a power failure could leave a complete name with incomplete content.
        file.sync_all().map_err(failed)?;
        drop(file);
        retry(|| fs::rename(&self.path, path)).map_err(failed)?;
        self.path.clear();
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Windows cannot delete an open file.
        drop(self.file.take());
        if !self.path.as_os_str().is_empty() {
            let _ = retry(|| fs::remove_file(&self.path));
        }
    }
}

/// Fixed end of the file. Before it come the places of the pictures and the key of the source.
#[derive(Debug, Clone, Default, PartialEq)]
struct Trailer {
    frames: u64,
    /// Zero for a sound file, otherwise the same as `frames`.
    pictures: u64,
    sound_at: u64,
    /// Stereo samples.
    samples: u64,
    index_at: u64,
    width: u32,
    height: u32,
    key_bytes: u32,
}

impl Trailer {
    const MAGIC: [u8; 8] = *b"SEKPRX01";
    const BYTES: usize = 60;

    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::BYTES);
        for value in [
            self.frames,
            self.pictures,
            self.sound_at,
            self.samples,
            self.index_at,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        for value in [self.width, self.height, self.key_bytes] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(Self::MAGIC);
        bytes
    }

    fn from_bytes(bytes: &[u8; Self::BYTES]) -> Option<Self> {
        bytes.ends_with(&Self::MAGIC).then(|| Self {
            frames: u64_at(bytes, 0),
            pictures: u64_at(bytes, 8),
            sound_at: u64_at(bytes, 16),
            samples: u64_at(bytes, 24),
            index_at: u64_at(bytes, 32),
            width: u32_at(bytes, 40),
            height: u32_at(bytes, 44),
            key_bytes: u32_at(bytes, 48),
        })
    }

    fn key_at(&self) -> u64 {
        self.index_at + self.pictures * PICTURE_BYTES
    }

    /// Length of the whole file. `None` if the values contradict each other.
    fn end(&self) -> Option<u64> {
        let sound = self.samples.checked_mul(SAMPLE_BYTES)?;
        let index = self.pictures.checked_mul(PICTURE_BYTES)?;
        let consistent = self.sound_at.checked_add(sound)? == self.index_at
            && (self.pictures == 0 || self.pictures == self.frames);
        self.index_at
            .checked_add(index)?
            .checked_add(u64::from(self.key_bytes) + Self::BYTES as u64)
            .filter(|_| consistent)
    }
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(std::array::from_fn(|n| bytes[at + n]))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(std::array::from_fn(|n| bytes[at + n]))
}

fn proxy_error(path: &Path, source: io::Error) -> ExportError {
    ExportError::Proxy {
        path: path.to_path_buf(),
        source,
    }
}
