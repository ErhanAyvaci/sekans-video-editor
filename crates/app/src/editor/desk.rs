//! The project on the table: what is selected, where the playhead is, and all changes.

use std::{collections::BTreeSet, ops::Range};

use sekans_project::{Clip, History, Item, Problem, Project, SoundLayer, Source, TextLayer};

use super::{
    playback::Playback,
    sources::{FileKind, Found},
};

const SECOND: u64 = sekans_sim::FRAMES_PER_SECOND as u64;
/// How long a new text is visible.
const NEW_TEXT: u64 = 3 * SECOND;
/// The finale is repeated from this many frames before the end, at this percentage of the speed.
const REPLAY: u32 = 3 * SECOND as u32;
const REPLAY_SPEED: u32 = 50;

pub struct Desk {
    history: History,
    /// [`Item::Project`] when nothing is.
    selected: Item,
    pub playback: Playback,
    /// Paths of the files that were not there when somebody looked.
    pub missing: BTreeSet<String>,
    /// Grows with every change of the project.
    revision: u64,
    /// Why the last action did not work.
    problem: Option<String>,
}

impl Desk {
    pub fn new(project: Project) -> Self {
        Self {
            history: History::new(project),
            selected: Item::Project,
            playback: Playback::default(),
            missing: BTreeSet::new(),
            revision: 0,
            problem: None,
        }
    }

    pub fn project(&self) -> &Project {
        self.history.project()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn selected(&self) -> Item {
        self.selected
    }

    pub fn select(&mut self, item: Item) {
        self.selected = item;
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn complain(&mut self, problem: impl Into<String>) {
        self.problem = Some(problem.into());
    }

    pub fn forget_problem(&mut self) {
        self.problem = None;
    }

    /// A change that is one step on the way back. `None` when it did not work; the user is told.
    pub fn edit<T>(
        &mut self,
        change: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) -> Option<T> {
        let result = self.history.edit(change);
        self.note(result)
    }

    /// Like [`edit`](Self::edit), but one step together with the changes before that have the same
    /// key.
    pub fn drag<T>(
        &mut self,
        key: &str,
        change: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) -> Option<T> {
        let result = self.history.drag(key, change);
        self.note(result)
    }

    pub fn end_drag(&mut self) {
        self.history.end_drag();
    }

    fn note<T>(&mut self, result: Result<T, Problem>) -> Option<T> {
        self.problem = result.as_ref().err().map(|problem| problem.message.clone());
        self.revision += u64::from(result.is_ok());
        result.ok()
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) {
        self.history.undo();
        self.revision += 1;
        self.problem = None;
    }

    pub fn redo(&mut self) {
        self.history.redo();
        self.revision += 1;
        self.problem = None;
    }

    /// Call it once in every frame: the playhead moves on, and nothing points to what is gone.
    pub fn update(&mut self, now: f64) {
        let duration = self.project().duration();
        self.playback.update(now, duration);
        if self.frames_of(self.selected).is_none() {
            self.selected = Item::Project;
        }
    }

    pub fn toggle(&mut self) {
        self.playback.toggle(self.project().duration());
    }

    pub fn seek(&mut self, frame: u64) {
        self.playback.seek(frame.min(self.project().duration()));
    }

    /// Moves the playhead by single frames.
    pub fn step(&mut self, frames: i64) {
        self.playback.pause();
        self.seek(self.playback.frame().saturating_add_signed(frames));
    }

    /// The file of the item if it is missing.
    pub fn missing_file(&self, item: Item) -> Option<&str> {
        let path = match item {
            Item::Clip(id) => match &self.project().clip(id)?.source {
                Source::Video { path } => path,
                Source::Simulation(_) => return None,
            },
            Item::Sound(id) => &self.project().sound(id)?.path,
            Item::Project | Item::Text(_) => return None,
        };
        self.missing.contains(path).then_some(path)
    }

    /// Where the item is on the timeline.
    pub fn frames_of(&self, item: Item) -> Option<Range<u64>> {
        let project = self.project();
        match item {
            Item::Project => None,
            Item::Clip(id) => project
                .clip_starts()
                .find(|(_, clip)| clip.id == id)
                .map(|(start, clip)| start..start + clip.length()),
            Item::Text(id) => project.text(id).map(TextLayer::frames),
            Item::Sound(id) => project.sound(id).map(SoundLayer::frames),
        }
    }

    /// The selected clip, and its number.
    fn selected_clip(&self) -> Option<(usize, &Clip)> {
        let mut clips = self.project().clips().iter().enumerate();
        clips.find(|(_, clip)| self.selected == Item::Clip(clip.id))
    }

    /// Cuts the clip under the playhead.
    pub fn split(&mut self) {
        let frame = self.playback.frame();
        if let Some(id) = self.edit(|project| project.split_clip(frame)) {
            self.selected = Item::Clip(id);
        }
    }

    pub fn delete_selected(&mut self) {
        let selected = self.selected;
        let done = self.edit(|project| match selected {
            Item::Project => Ok(()),
            Item::Clip(id) => project.remove_clip(id),
            Item::Text(id) => project.remove_text(id),
            Item::Sound(id) => project.remove_sound(id),
        });
        if done.is_some() {
            self.selected = Item::Project;
        }
    }

    /// Whether the selected clip has a neighbor on that side.
    pub fn can_move_clip(&self, places: isize) -> bool {
        self.selected_clip().is_some_and(|(index, _)| {
            index
                .checked_add_signed(places)
                .is_some_and(|index| index < self.project().clips().len())
        })
    }

    /// Changes the place of the selected clip.
    pub fn move_clip(&mut self, places: isize) {
        let selected = self.selected_clip().map(|(index, clip)| (index, clip.id));
        if let Some((index, id)) = selected
            && let Some(index) = index.checked_add_signed(places)
        {
            self.edit(|project| project.move_clip(id, index));
        }
    }

    /// Shows the end of the game in the selected clip once more, slowly.
    pub fn add_replay(&mut self) {
        let Some((_, clip)) = self.selected_clip() else {
            return;
        };
        let (id, end) = (clip.id, clip.source_frames);
        let start = end.saturating_sub(REPLAY);
        if let Some(id) = self.edit(|project| project.add_replay(id, start, end, REPLAY_SPEED)) {
            self.select_and_seek(Item::Clip(id));
        }
    }

    /// At the playhead, but visible.
    pub fn add_text(&mut self) {
        let last = self.project().duration().saturating_sub(NEW_TEXT);
        let start = self.playback.frame().min(last);
        let text = TextLayer::new("Yazı", start, NEW_TEXT);
        if let Some(id) = self.edit(|project| project.add_text(text)) {
            self.selected = Item::Text(id);
        }
    }

    /// Clips go to the end, sounds to the playhead. Files that were missing keep their places.
    pub fn add(&mut self, found: Found) {
        let at = self.playback.frame();
        let added = self.edit(|project| {
            let end = project.clips().len();
            match found {
                Found::Game(config, frames) => project
                    .add_clip(end, Source::Simulation(config), frames)
                    .map(Item::Clip),
                Found::File(FileKind::Video, path, frames) => project
                    .add_clip(end, Source::Video { path }, frames)
                    .map(Item::Clip),
                Found::File(FileKind::Sound(kind), path, frames) => project
                    .add_sound(SoundLayer::new(kind, path, frames, at))
                    .map(Item::Sound),
                Found::Links(links) => {
                    for (old, new, frames) in links {
                        // Fails when nothing uses that file any more.
                        let _ = project.relink_file(&old, &new, frames);
                    }
                    Ok(Item::Project)
                }
            }
        });
        if let Some(item) = added.filter(|item| *item != Item::Project) {
            self.select_and_seek(item);
        }
    }

    fn select_and_seek(&mut self, item: Item) {
        self.selected = item;
        if let Some(frames) = self.frames_of(item) {
            self.playback.pause();
            self.seek(frames.start);
        }
    }
}
