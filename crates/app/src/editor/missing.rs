//! Files of the project that are gone, and how they are found again.

use std::{
    collections::BTreeSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use eframe::egui;
use sekans_project::{Project, Source};

use super::{
    desk::Desk,
    sources::{FileKind, Files, Found, Outcome, Search, into_text},
    time,
    timeline::file_name,
};

/// A file that the project uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Used {
    pub path: String,
    kind: FileKind,
    /// So many of its frames have to exist.
    frames: u32,
}

/// Every file once, in the order of the project.
pub fn used_files(project: &Project) -> Vec<Used> {
    let clips = project
        .clips()
        .iter()
        .filter_map(|clip| match &clip.source {
            Source::Video { path } => Some((path, FileKind::Video, clip.end)),
            Source::Simulation(_) => None,
        });
    let sounds = project.sounds().iter();
    let sounds = sounds.map(|sound| (&sound.path, FileKind::Sound(sound.kind), sound.source_end));
    let mut files: Vec<Used> = Vec::new();
    for (path, kind, frames) in clips.chain(sounds) {
        match files.iter_mut().find(|file| file.path == *path) {
            Some(file) => file.frames = file.frames.max(frames),
            None => files.push(Used {
                path: path.clone(),
                kind,
                frames,
            }),
        }
    }
    files
}

/// Looks whether the files are there: when others are used, and when the window comes to the
/// front. A disk may take long to answer, so this has a thread of its own.
#[derive(Default)]
pub struct Watch {
    revision: Option<u64>,
    paths: Vec<String>,
    is_due: bool,
    check: Option<Receiver<BTreeSet<String>>>,
}

impl Watch {
    /// Looks again soon.
    pub fn look(&mut self) {
        self.is_due = true;
    }

    #[cfg(test)]
    pub fn is_quiet(&self) -> bool {
        self.revision.is_some() && !self.is_due && self.check.is_none()
    }

    /// Call it once in every frame.
    pub fn update(&mut self, ui: &egui::Ui, desk: &mut Desk, files: &Arc<dyn Files>) {
        match self.check.as_ref().map(Receiver::try_recv) {
            Some(Ok(missing)) => {
                desk.missing = missing;
                self.check = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.check = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.revision != Some(desk.revision()) {
            self.revision = Some(desk.revision());
            let files = used_files(desk.project()).into_iter();
            let paths: Vec<_> = files.map(|file| file.path).collect();
            if self.paths != paths {
                self.paths = paths;
                self.is_due = true;
            }
        }
        let front = egui::Event::WindowFocused(true);
        self.is_due |= ui.input(|input| input.events.contains(&front));
        if self.is_due && self.check.is_none() {
            self.is_due = false;
            if self.paths.is_empty() {
                desk.missing.clear();
                return;
            }
            self.check = Some(start(
                self.paths.clone(),
                Arc::clone(files),
                ui.ctx().clone(),
            ));
        }
    }
}

fn start(
    paths: Vec<String>,
    files: Arc<dyn Files>,
    ctx: egui::Context,
) -> Receiver<BTreeSet<String>> {
    let (sender, missing) = mpsc::channel();
    // Without a thread the sender is dropped, and nothing is known.
    let _ = thread::Builder::new()
        .name("missing files".to_owned())
        .spawn(move || {
            let is_gone = |path: &String| !files.exists(Path::new(path));
            let _ = sender.send(paths.into_iter().filter(is_gone).collect());
            ctx.request_repaint();
        });
    missing
}

/// Lets the user show where the file is now. Others that are missing from the same folder are
/// found with it if they moved along.
pub fn find(desk: &Desk, path: &str, files: Arc<dyn Files>) -> Option<Search> {
    let mut missing = used_files(desk.project());
    missing.retain(|file| desk.missing.contains(&file.path));
    let index = missing.iter().position(|file| file.path == path)?;
    let lost = missing.remove(index);
    let folder = |path: &str| Path::new(path).parent().map(Path::to_owned);
    missing.retain(|file| folder(&file.path) == folder(&lost.path));
    Some(Search::start("Dosya inceleniyor...", move |is_cancelled| {
        relink(&lost, missing, &*files, is_cancelled)
    }))
}

fn relink(lost: &Used, others: Vec<Used>, files: &dyn Files, is_cancelled: &AtomicBool) -> Outcome {
    let Some(new) = files.choose(lost.kind) else {
        return Ok(None);
    };
    let frames = files.inspect(lost.kind, &new, is_cancelled)?;
    let new_path = into_text(new.clone())?;
    if frames < lost.frames {
        return Err(format!(
            "“{}” çok kısa: {} sürüyor; projede {} anına kadar kullanılıyor. Daha uzun bir dosya \
             seç.",
            file_name(&new_path),
            time::format(frames.into()),
            time::format(lost.frames.into()),
        ));
    }
    let mut links = vec![(lost.path.clone(), new_path, frames)];
    for other in others {
        let path = new.with_file_name(file_name(&other.path));
        if is_cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // One that does not fit stays missing.
        if files.exists(&path)
            && let Ok(frames) = files.inspect(other.kind, &path, is_cancelled)
            && frames >= other.frames
            && let Ok(path) = into_text(path)
        {
            links.push((other.path, path, frames));
        }
    }
    Ok(Some(Found::Links(links)))
}
