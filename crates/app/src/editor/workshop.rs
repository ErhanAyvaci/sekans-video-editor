//! Looks into files and makes what the preview needs, with FFmpeg. Everything here may take long
//! and never runs on the thread of the interface.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use sekans_export::{
    CancelToken, ExportError, FfmpegTools,
    media::{
        MediaFile, Proxy, ProxySource, SAMPLES_PER_FRAME, SoundSource, inspect, prune_proxies,
    },
    project::simulation_sound,
};
use sekans_project::Source;

use super::{
    prepare::{Maker, Order, Product, Report},
    sources::FileKind,
};
use crate::sound::{Recorder, Tape};

/// The small copies may take up this much. A minute of a game has about 240 MB.
const MOST_BYTES: u64 = 10 * 1024 * 1024 * 1024;

/// A small copy of a source, with instant access to every frame. Two are only equal if they are
/// the same one.
#[derive(Debug)]
pub struct SmallCopy {
    pub path: PathBuf,
    pub has_pictures: bool,
    pub has_sound: bool,
}

impl PartialEq for SmallCopy {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

pub struct Workshop {
    /// Where the copies are kept.
    folder: PathBuf,
    /// Finding FFmpeg takes a second, so it is only done once.
    tools: Mutex<Option<FfmpegTools>>,
    /// What was inspected so far. That reads the whole file.
    files: Mutex<BTreeMap<PathBuf, MediaFile>>,
}

impl Workshop {
    /// Does nothing yet.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            tools: Mutex::default(),
            files: Mutex::default(),
        }
    }

    fn tools(&self) -> Result<FfmpegTools, ExportError> {
        let mut known = lock(&self.tools);
        if let Some(tools) = &*known {
            return Ok(tools.clone());
        }
        let tools = FfmpegTools::from_path()?;
        *known = Some(tools.clone());
        Ok(tools)
    }

    fn inspect(&self, path: &Path, cancel: &CancelToken) -> Result<MediaFile, ExportError> {
        let known = lock(&self.files).get(path).cloned();
        if let Some(file) = known.filter(|file| file.check_unchanged().is_ok()) {
            return Ok(file);
        }
        let file = inspect(&self.tools()?, path, cancel)?;
        lock(&self.files).insert(path.to_owned(), file.clone());
        Ok(file)
    }

    /// Length of a file in frames, or why it cannot be used like this.
    pub fn length(&self, kind: FileKind, path: &Path, cancel: &CancelToken) -> Result<u32, String> {
        let file = self.inspect(path, cancel);
        let file = file.map_err(|error| explain(&error, "Dosya eklemek"))?;
        match kind {
            FileKind::Video if file.video.is_none() => {
                return Err(
                    "Bu dosyada görüntü yok, yalnızca ses var. “Müzik ekle” veya “Ses kaydı \
                     ekle” ile ekleyebilirsin."
                        .to_owned(),
                );
            }
            FileKind::Sound(_) if !file.has_sound => {
                return Err("Bu dosyada ses yok; başka bir dosya seç.".to_owned());
            }
            _ => {}
        }
        whole_length(file.frames)
    }

    fn copy(
        &self,
        source: &Source,
        cancel: &CancelToken,
        report: Report,
    ) -> Result<SmallCopy, ExportError> {
        let folder = &self.folder;
        let proxy = match source {
            Source::Simulation(config) => {
                let source = ProxySource::Simulation(config);
                match Proxy::find(source, folder)? {
                    Some(proxy) => proxy,
                    None => Proxy::create(&self.tools()?, source, folder, cancel, report)?,
                }
            }
            Source::Video { path } => {
                let path = Path::new(path);
                match Proxy::find_file(path, folder)? {
                    Some(proxy) => proxy,
                    None => {
                        let file = self.inspect(path, cancel)?;
                        let source = ProxySource::Media(&file);
                        Proxy::create(&self.tools()?, source, folder, cancel, report)?
                    }
                }
            }
        };
        Ok(SmallCopy {
            path: proxy.path().to_owned(),
            has_pictures: proxy.size() != (0, 0),
            has_sound: proxy.has_sound(),
        })
    }

    fn sound(
        &self,
        source: &Source,
        (from, frames, speed): (u32, u64, u32),
        cancel: &CancelToken,
    ) -> Result<Tape, ExportError> {
        let failed = |source: io::Error| ExportError::Proxy {
            path: self.folder.clone(),
            source,
        };
        let mut recorder = Recorder::start(&self.folder).map_err(failed)?;
        match source {
            Source::Simulation(config) => {
                let sound = simulation_sound(config, from, frames, speed, cancel)?;
                recorder.write(&sound).map_err(failed)?;
            }
            Source::Video { path } => {
                let file = self.inspect(Path::new(path), cancel)?;
                if file.has_sound {
                    let tools = self.tools()?;
                    let mut source =
                        SoundSource::open(&tools, &file, from.into(), frames, speed, cancel)?;
                    let mut second = vec![[0.0; 2]; SAMPLES_PER_FRAME * 60];
                    loop {
                        match source.read(&mut second)? {
                            0 => break,
                            count => recorder.write(&second[..count]).map_err(failed)?,
                        }
                    }
                }
            }
        }
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        recorder.finish().map_err(failed)
    }
}

impl Maker for Workshop {
    fn make(&self, order: &Order, cancel: &CancelToken, report: Report) -> Result<Product, String> {
        let product = match order {
            Order::Copy(source) => self
                .copy(source, cancel, report)
                .map(|copy| Product::Copy(Arc::new(copy))),
            Order::Sound(part) => {
                let range = (part.from, part.frames, part.speed);
                self.sound(&part.source, range, cancel)
                    .map(|tape| Product::Tape(Arc::new(tape)))
            }
        };
        product.map_err(|error| explain(&error, "Önizleme"))
    }

    fn discard(&self, copy: &SmallCopy) {
        // If it stays, making it again finds it damaged once more.
        let _ = fs::remove_file(&copy.path);
    }

    fn tidy(&self, used: &[PathBuf]) {
        // What could not be deleted now gets its turn next time.
        let _ = prune_proxies(&self.folder, MOST_BYTES, used);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Projects count in 32 bits.
fn whole_length(frames: u64) -> Result<u32, String> {
    u32::try_from(frames).map_err(|_| "Bu dosya eklenemeyecek kadar uzun.".to_owned())
}

/// What the user can do about it. `purpose` is what did not work.
fn explain(error: &ExportError, purpose: &str) -> String {
    match error {
        ExportError::ToolNotFound(_) => format!(
            "{purpose} için FFmpeg adlı ücretsiz program gerekiyor, ama bu bilgisayarda \
             bulunamadı. Başlat menüsünden PowerShell'i aç, “winget install Gyan.FFmpeg” yazıp \
             Enter'a bas; bitince Sekans'ı kapatıp yeniden aç."
        ),
        ExportError::Crashed(_) => {
            "Önizleme beklenmedik biçimde durdu; ekran kartı sürücüsü çökmüş olabilir. Yeniden dene."
                .to_owned()
        }
        // The name is known from elsewhere, and the folder makes it too long.
        _ => about_file(error).map_or_else(|| error.to_string(), |(_, message)| message),
    }
}

/// The file that cannot be used, and why, without its path. `None` if it is about something else.
pub fn about_file(error: &ExportError) -> Option<(&Path, String)> {
    let (ExportError::MediaOpen { path, .. }
    | ExportError::MediaUnsupported { path, .. }
    | ExportError::MediaDamaged { path, .. }
    | ExportError::MediaEmpty(path)
    | ExportError::MediaChanged(path)) = error
    else {
        return None;
    };
    let (message, shown) = (error.to_string(), path.display());
    let message = message.replace(&format!(": {shown}"), ".");
    Some((path, message.replace(&format!(" {shown}"), "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_are_short_and_tell_what_to_do() {
        let path = PathBuf::from("C:\\Uzun klasör\\tatil.mp4");
        let source = |kind: io::ErrorKind| io::Error::from(kind);
        for (error, end) in [
            (
                ExportError::MediaOpen {
                    path: path.clone(),
                    source: source(io::ErrorKind::NotFound),
                },
                "silinmiş olabilir.",
            ),
            (
                ExportError::MediaOpen {
                    path: path.clone(),
                    source: source(io::ErrorKind::PermissionDenied),
                },
                "erişim izni yok.",
            ),
            (ExportError::MediaEmpty(path.clone()), "ses yok."),
            (ExportError::ToolNotFound(path), "yeniden aç."),
        ] {
            let message = explain(&error, "Önizleme");
            assert!(message.ends_with(end), "{message}");
        }
    }

    #[test]
    fn a_length_that_no_project_can_hold_is_refused() {
        assert_eq!(whole_length(u32::MAX.into()), Ok(u32::MAX));
        let problem = whole_length(u64::from(u32::MAX) + 1).unwrap_err();
        assert!(problem.contains("uzun"));
    }
}
