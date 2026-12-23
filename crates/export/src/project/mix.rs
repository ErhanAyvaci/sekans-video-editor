use std::cell::RefCell;
use std::ops::ControlFlow;
use std::path::Path;
use std::rc::Rc;

use sekans_audio::{Frame, Mixer, Samples, Track, mix_down};
use sekans_config::ProjectConfig;
use sekans_project::Source;

use super::export::Files;
use super::plan::{PlannedSound, SoundOrigin};
use super::sound::simulation_sound;
use crate::media::{MediaFile, SAMPLES_PER_FRAME, SoundSource};
use crate::{CancelToken, ExportError, FfmpegTools};

/// Samples that are read from a file at once (0.1 s).
const CHUNK: usize = 4800;

/// Writes the sound of a project. `mixed` gets the number of finished frames, about once for every
/// second of the video. Parts with the volume 0 are not read.
pub(super) fn mix_project(
    tools: &FfmpegTools,
    plan: &[PlannedSound],
    files: &Files,
    frames: u64,
    wav: &Path,
    cancel: &CancelToken,
    mixed: &mut dyn FnMut(u64),
) -> Result<(), ExportError> {
    mixed(0);
    let context = Context {
        tools,
        cancel,
        failure: RefCell::new(None),
    };
    let mut mixer = Mixer::new(
        tracks(plan, files, &context),
        frames * SAMPLES_PER_FRAME as u64,
    );
    let written = mix_down(&mut mixer, wav, |samples| {
        if cancel.is_cancelled() || context.failure.borrow().is_some() {
            return ControlFlow::Break(());
        }
        mixed(samples / SAMPLES_PER_FRAME as u64);
        ControlFlow::Continue(())
    });
    if cancel.is_cancelled() {
        return Err(ExportError::Cancelled);
    }
    if let Some(error) = context.failure.take() {
        return Err(error);
    }
    written.map(|_| ()).map_err(|source| ExportError::Output {
        path: wav.to_path_buf(),
        source,
    })
}

fn tracks<'a>(
    plan: &[PlannedSound<'a>],
    files: &'a Files,
    context: &'a Context<'a>,
) -> Vec<Track<Part<'a>>> {
    let mut tracks: Vec<Track<Part>> = Vec::new();
    // Index in the plan of the newest track.
    let mut newest = None;
    for (index, sound) in plan.iter().enumerate() {
        let origin = match sound.origin {
            SoundOrigin::Clip(clip) => match &clip.source {
                Source::Simulation(config) => Origin::Game(config),
                Source::Video { path } => Origin::File(&files[path.as_str()]),
            },
            SoundOrigin::Layer(layer) => Origin::File(&files[layer.path.as_str()]),
        };
        let is_silent = matches!(origin, Origin::File(file) if !file.has_sound);
        if is_silent || sound.volume <= 0.0 {
            continue;
        }
        // After a silent part there is nothing to go on from: the edges have to be rounded.
        let before = tracks
            .last()
            .filter(|_| newest.is_some() && sound.continues == newest);
        let samples = if let Some(before) = before {
            // Read in one go, so there is no seam at all.
            let part = &before.samples;
            part.recording.borrow_mut().length += sound.length;
            Part {
                recording: Rc::clone(&part.recording),
                offset: part.offset + before.length,
            }
        } else {
            Part {
                recording: Rc::new(RefCell::new(Recording {
                    context,
                    origin,
                    from: sound.from,
                    speed: sound.speed,
                    length: sound.length,
                    state: State::Waiting,
                    piece: Vec::new(),
                    piece_start: 0,
                })),
                offset: 0,
            }
        };
        let continues = before.map(|_| tracks.len() - 1);
        tracks.push(Track {
            start: sound.start,
            length: sound.length,
            volume: sound.volume,
            fade_in: sound.fade_in,
            fade_out: sound.fade_out,
            continues,
            samples,
        });
        newest = Some(index);
    }
    tracks
}

struct Context<'a> {
    tools: &'a FfmpegTools,
    cancel: &'a CancelToken,
    /// The first error. The mixer cannot pass it on.
    failure: RefCell<Option<ExportError>>,
}

/// The sound of one track.
struct Part<'a> {
    recording: Rc<RefCell<Recording<'a>>>,
    /// Where the part begins in the recording.
    offset: u64,
}

impl Samples for Part<'_> {
    fn read(&mut self, start: u64, out: &mut [Frame]) {
        self.recording.borrow_mut().read(self.offset + start, out);
    }
}

#[derive(Clone, Copy)]
enum Origin<'a> {
    Game(&'a ProjectConfig),
    File(&'a MediaFile),
}

/// Sound that is read without interruption, for one part or several that follow each other. It is
/// opened when it is first heard and closed at its end, so that only what plays takes up memory.
struct Recording<'a> {
    context: &'a Context<'a>,
    origin: Origin<'a>,
    /// First frame of the source.
    from: u32,
    speed: u32,
    /// In samples.
    length: u64,
    state: State,
    /// The sound around the place that was read last. The mixer reads the first few milliseconds
    /// twice.
    piece: Vec<Frame>,
    piece_start: u64,
}

enum State {
    Waiting,
    Open(SoundSource),
    /// Everything is in the piece, or there has been an error.
    Read,
}

impl Recording<'_> {
    fn read(&mut self, mut at: u64, mut out: &mut [Frame]) {
        while !out.is_empty() && at < self.length {
            let piece = at
                .checked_sub(self.piece_start)
                .and_then(|skip| self.piece.get(usize::try_from(skip).ok()?..))
                .unwrap_or_default();
            if piece.is_empty() {
                match self.next_piece() {
                    Ok(true) => continue,
                    Ok(false) => return,
                    Err(error) => {
                        self.state = State::Read;
                        self.piece = Vec::new();
                        self.context.failure.borrow_mut().get_or_insert(error);
                        return;
                    }
                }
            }
            let count = piece.len().min(out.len());
            let (now, rest) = out.split_at_mut(count);
            now.copy_from_slice(&piece[..count]);
            at += count as u64;
            out = rest;
        }
        if at >= self.length {
            self.state = State::Read;
            self.piece = Vec::new();
        }
    }

    /// Returns `false` at the end.
    fn next_piece(&mut self) -> Result<bool, ExportError> {
        let Context { tools, cancel, .. } = self.context;
        let frames = self.length / SAMPLES_PER_FRAME as u64;
        if matches!(self.state, State::Waiting) {
            let from = u64::from(self.from);
            self.state = match self.origin {
                Origin::File(file) => State::Open(SoundSource::open(
                    tools, file, from, frames, self.speed, cancel,
                )?),
                Origin::Game(config) => {
                    self.piece = simulation_sound(config, self.from, frames, self.speed, cancel)?;
                    State::Read
                }
            };
            if !self.piece.is_empty() {
                return Ok(true);
            }
        }
        let State::Open(source) = &mut self.state else {
            return Ok(false);
        };
        self.piece_start += self.piece.len() as u64;
        self.piece.resize(CHUNK, [0.0; 2]);
        let count = source.read(&mut self.piece)?;
        self.piece.truncate(count);
        Ok(count > 0)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::sync::Arc;

    use sekans_audio::{Score, mix, write_wav};
    use sekans_project::Project;

    use super::*;
    use crate::draw::rehearse;
    use crate::project::sounds;

    #[test]
    fn a_whole_game_sounds_as_on_its_own() {
        let Ok(tools) = FfmpegTools::from_path() else {
            let _ = writeln!(std::io::stderr(), "ATLANDI: FFmpeg bulunamadı");
            return;
        };
        let cancel = CancelToken::new();
        let config = Arc::new(crate::project::sound::tests::config());
        let run = rehearse(&config, &cancel, |_| {}).unwrap();
        let folder = std::env::temp_dir().join(format!("sekans-mix-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let [own, mixed] = ["own.wav", "mixed.wav"].map(|name| folder.join(name));
        let score = Score::from_events(&run.events, run.duration);
        write_wav(&own, &mix(&config.sound, &score).unwrap()).unwrap();

        let mut project = Project::new("");
        let source = Source::Simulation(Arc::clone(&config));
        project.add_clip(0, source, run.frames as u32).unwrap();
        let write = |project: &Project| {
            let (plan, files) = (sounds(project), Files::new());
            mix_project(
                &tools,
                &plan,
                &files,
                run.frames,
                &mixed,
                &cancel,
                &mut |_| {},
            )
            .unwrap();
            fs::read(&mixed).unwrap()
        };
        let whole = write(&project);
        // A cut in the middle of the game changes nothing either.
        project.split_clip(run.frames / 2).unwrap();
        let split = write(&project);
        let own = fs::read(&own).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let sample =
            |bytes: &[u8], at: usize| i16::from_le_bytes([bytes[at * 2 + 44], bytes[at * 2 + 45]]);
        let different: Vec<_> = (0..(own.len() - 44) / 2)
            .map(|at| (at / 2, sample(&own, at), sample(&whole, at)))
            .filter(|(_, own, mixed)| own != mixed)
            .collect();
        assert_eq!(own.len(), whole.len());
        assert!(
            different.is_empty(),
            "{} / {}: {:?}",
            different.len(),
            own.len() / 4,
            &different[..different.len().min(400)]
        );
        assert!(whole == split);
    }
}
