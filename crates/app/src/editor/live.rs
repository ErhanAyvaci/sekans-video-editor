//! The preview of the editor: prepares the sources, shows the picture and plays the sound.

use std::sync::Arc;

use eframe::{
    egui::{self, Rect},
    egui_wgpu::RenderState,
};
use sekans_export::{
    media::SAMPLES_PER_FRAME,
    project::{PlannedSound, sounds},
};
use sekans_project::Project;
use sekans_render::RenderError;

use super::{
    desk::Desk,
    prepare::{Copy, Preparations, part_of, source_of},
    stage::{LiveStage, Stage, TextPlace, View},
    workshop::Workshop,
};
use crate::sound::timeline::{Part, Piece, TimelineSound};

pub struct Live {
    pub preparations: Preparations,
    stage: Box<dyn Stage>,
    sound: TimelineSound,
    /// Revision of the project and version of the preparations that the sound knows.
    heard: Option<(u64, u64)>,
}

impl Live {
    /// On the graphics device of the window. Nothing is prepared before the first
    /// [`update`](Self::update).
    pub fn new(
        state: &RenderState,
        ctx: &egui::Context,
        workshop: Arc<Workshop>,
    ) -> Result<Self, RenderError> {
        let wake = || {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        Ok(Self::with(
            Preparations::new(workshop, wake()),
            Box::new(LiveStage::new(state, ctx.clone())?),
            TimelineSound::new(wake()),
        ))
    }

    pub fn with(preparations: Preparations, stage: Box<dyn Stage>, sound: TimelineSound) -> Self {
        Self {
            preparations,
            stage,
            sound,
            heard: None,
        }
    }

    /// Another project follows, whose revisions start over.
    pub fn forget(&mut self) {
        self.preparations.forget_revision();
        self.stage.forget();
        self.heard = None;
    }

    /// Call it once in every frame, after the playhead has moved. `now` is any clock in seconds.
    pub fn update(&mut self, desk: &mut Desk, now: f64) {
        let (project, revision) = (desk.project(), desk.revision());
        let frame = shown_frame(desk);
        self.preparations
            .update(project, revision, frame, &desk.missing, now);
        let version = (revision, self.preparations.version());
        if self.sound.is_possible() && self.heard != Some(version) {
            self.heard = Some(version);
            let length = project.duration() * SAMPLES_PER_FRAME as u64;
            self.sound.set(parts(project, &self.preparations), length);
        }
        self.sound.update(&mut desk.playback);
    }

    /// Falls silent at once when the playback was paused and no [`update`](Self::update) follows.
    pub fn hush(&mut self, desk: &mut Desk) {
        self.sound.update(&mut desk.playback);
    }

    /// Waits until no thread is left. Nothing is shown or heard any more.
    pub fn finish(&mut self) {
        self.preparations.finish();
        self.stage.finish();
        self.sound.finish();
    }

    pub fn paint(&mut self, ui: &mut egui::Ui, desk: &Desk, area: Rect) {
        let view = View {
            project: desk.project(),
            revision: desk.revision(),
            frame: shown_frame(desk),
            preparations: &mut self.preparations,
        };
        self.stage.paint(ui, view, area);
    }

    /// The texts in the picture, from back to front.
    pub fn text_places(&mut self, desk: &Desk) -> Vec<TextPlace> {
        self.stage.text_places(desk.project(), shown_frame(desk))
    }
}

/// The playhead may be behind the last frame.
fn shown_frame(desk: &Desk) -> u64 {
    let last = desk.project().duration().saturating_sub(1);
    desk.playback.frame().min(last)
}

/// Everything that is heard, as far as it is ready.
fn parts(project: &Project, preparations: &Preparations) -> Vec<Part> {
    let sounds = sounds(project);
    let part = |sound: &PlannedSound| Part {
        start: sound.start,
        length: sound.length,
        volume: sound.volume,
        fade_in: sound.fade_in,
        fade_out: sound.fade_out,
        continues: sound.continues,
        piece: piece(sound, preparations),
    };
    sounds.iter().map(part).collect()
}

fn piece(sound: &PlannedSound, preparations: &Preparations) -> Piece {
    let samples = |frame: u64| frame * SAMPLES_PER_FRAME as u64;
    if sound.speed == 100 {
        return match preparations.copy(&source_of(sound)) {
            Copy::Ready(copy) if copy.has_sound => {
                Piece::Copy(Arc::clone(copy), samples(sound.from.into()))
            }
            _ => Piece::Silence,
        };
    }
    let part = part_of(sound);
    let tape = part.as_ref().and_then(|part| preparations.tape(part));
    tape.map_or(Piece::Silence, |(tape, from)| {
        Piece::Tape(Arc::clone(tape), samples(from))
    })
}
