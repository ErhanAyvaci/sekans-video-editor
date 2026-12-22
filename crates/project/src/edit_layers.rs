//! Editing texts and sounds, and following files that moved. An edit that fails changes nothing.

use crate::validate::{check, sound_problems, text_problems};
use crate::{Item, Problem, Project, SoundLayer, Source, TextLayer};

impl Project {
    /// Adds a text in front of the others and returns its id. The id in `text` is ignored.
    pub fn add_text(&mut self, mut text: TextLayer) -> Result<u64, Problem> {
        check(text_problems(&text))?;
        text.id = self.take_id()?;
        let id = text.id;
        self.texts.push(text);
        Ok(id)
    }

    /// Puts `text` in the place of the text with the same id.
    pub fn replace_text(&mut self, text: TextLayer) -> Result<(), Problem> {
        let index = self.text_index(text.id)?;
        check(text_problems(&text))?;
        self.texts[index] = text;
        Ok(())
    }

    /// Makes the text appear at frame `start` of the timeline.
    pub fn move_text(&mut self, id: u64, start: u64) -> Result<(), Problem> {
        let text = self.texts[self.text_index(id)?].clone();
        self.replace_text(TextLayer { start, ..text })
    }

    pub fn remove_text(&mut self, id: u64) -> Result<(), Problem> {
        let index = self.text_index(id)?;
        self.texts.remove(index);
        Ok(())
    }

    /// Adds a sound and returns its id. The id in `sound` is ignored.
    pub fn add_sound(&mut self, mut sound: SoundLayer) -> Result<u64, Problem> {
        check(sound_problems(&sound))?;
        sound.id = self.take_id()?;
        let id = sound.id;
        self.sounds.push(sound);
        Ok(id)
    }

    /// Puts `sound` in the place of the sound with the same id.
    pub fn replace_sound(&mut self, sound: SoundLayer) -> Result<(), Problem> {
        let index = self.sound_index(sound.id)?;
        check(sound_problems(&sound))?;
        self.sounds[index] = sound;
        Ok(())
    }

    /// Makes the sound begin at frame `start` of the timeline.
    pub fn move_sound(&mut self, id: u64, start: u64) -> Result<(), Problem> {
        let sound = self.sounds[self.sound_index(id)?].clone();
        self.replace_sound(SoundLayer { start, ..sound })
    }

    pub fn remove_sound(&mut self, id: u64) -> Result<(), Problem> {
        let index = self.sound_index(id)?;
        self.sounds.remove(index);
        Ok(())
    }

    /// The file `old` is now at `new` and has `source_frames` frames, for every clip and sound that
    /// uses it. Returns how many do. Fails if one of them uses more than that.
    pub fn relink_file(
        &mut self,
        old: &str,
        new: &str,
        source_frames: u32,
    ) -> Result<usize, Problem> {
        if new.trim().is_empty() {
            return Err(Problem::new(Item::Project, "Yeni dosya yolu boş."));
        }
        let clips = self.clips.iter_mut().filter_map(|clip| {
            let Source::Video { path } = &mut clip.source else {
                return None;
            };
            Some((path, &mut clip.source_frames, clip.end))
        });
        let sounds = self
            .sounds
            .iter_mut()
            .map(|sound| (&mut sound.path, &mut sound.source_frames, sound.source_end));
        let users: Vec<_> = clips
            .chain(sounds)
            .filter(|(path, ..)| *path == old)
            .collect();
        if users.is_empty() {
            return Err(Problem::new(
                Item::Project,
                format!("Projede bu dosya kullanılmıyor: {old}"),
            ));
        }
        if users.iter().any(|(_, _, end)| *end > source_frames) {
            return Err(Problem::new(
                Item::Project,
                "Yeni dosya, projede kullanılan bölümden kısa.",
            ));
        }
        let count = users.len();
        for (path, frames, _) in users {
            new.clone_into(path);
            *frames = source_frames;
        }
        Ok(count)
    }

    fn text_index(&self, id: u64) -> Result<usize, Problem> {
        self.texts
            .iter()
            .position(|text| text.id == id)
            .ok_or_else(|| Problem::new(Item::Text(id), "Bu yazı artık yok."))
    }

    fn sound_index(&self, id: u64) -> Result<usize, Problem> {
        self.sounds
            .iter()
            .position(|sound| sound.id == id)
            .ok_or_else(|| Problem::new(Item::Sound(id), "Bu ses artık yok."))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::SoundKind;

    #[test]
    fn texts_are_added_changed_moved_and_removed() {
        let mut project = Project::new("");
        assert_eq!(project.add_text(TextLayer::new("a", 0, 10)), Ok(1));
        assert_eq!(project.add_text(TextLayer::new("b", 0, 10)), Ok(2));
        let mut changed = project.text(1).unwrap().clone();
        changed.text = "yeni".to_owned();
        changed.size = 100.0;
        project.replace_text(changed.clone()).unwrap();
        project.move_text(1, 77).unwrap();
        changed.start = 77;
        assert_eq!(project.texts()[0], changed);
        project.remove_text(1).unwrap();
        assert_eq!(project.texts().len(), 1);

        let before = project.clone();
        assert!(project.add_text(TextLayer::new("", 0, 10)).is_err());
        assert!(project.add_text(TextLayer::new("a", 0, 0)).is_err());
        assert!(project.move_text(2, u64::MAX).is_err());
        let problem = project.replace_text(changed).unwrap_err();
        assert_eq!(problem.item, Item::Text(1));
        assert_eq!(problem.to_string(), "Bu yazı artık yok.");
        assert!(project.move_text(1, 0).is_err());
        assert!(project.remove_text(1).is_err());
        assert_eq!(project, before);
        project.move_text(2, u64::MAX - 10).unwrap();
    }

    #[test]
    fn sounds_are_added_changed_moved_and_removed() {
        let mut project = Project::new("");
        let sound = SoundLayer::new(SoundKind::Voice, "a.wav", 60, 5);
        assert_eq!(project.add_sound(sound.clone()), Ok(1));
        assert_eq!(project.add_sound(sound.clone()), Ok(2));
        let mut changed = project.sound(1).unwrap().clone();
        changed.source_start = 59;
        changed.transcript = "Selam".to_owned();
        project.replace_sound(changed.clone()).unwrap();
        project.move_sound(1, 9).unwrap();
        changed.start = 9;
        assert_eq!(project.sounds()[0], changed);
        project.remove_sound(1).unwrap();
        assert_eq!(project.sounds().len(), 1);

        let before = project.clone();
        let empty = SoundLayer::new(SoundKind::Music, "a.wav", 0, 0);
        assert!(project.add_sound(empty).is_err());
        assert!(project.move_sound(2, u64::MAX).is_err());
        let problem = project.replace_sound(changed).unwrap_err();
        assert_eq!(problem.to_string(), "Bu ses artık yok.");
        assert!(project.move_sound(1, 0).is_err());
        assert!(project.remove_sound(1).is_err());
        assert_eq!(project, before);
    }

    #[test]
    fn a_moved_file_is_found_everywhere() {
        let video = |path: &str| Source::Video { path: path.into() };
        let mut project = Project::new("");
        project.add_clip(0, video("a.mp4"), 10).unwrap();
        project.split_clip(5).unwrap();
        project.add_clip(0, video("b.mp4"), 10).unwrap();
        project
            .add_clip(0, Source::Simulation(Arc::default()), 10)
            .unwrap();
        project
            .add_sound(SoundLayer::new(SoundKind::Music, "a.mp4", 10, 0))
            .unwrap();
        assert_eq!(project.relink_file("a.mp4", "D:/a.mp4", 12), Ok(3));
        assert_eq!(project.clip(2).unwrap().source_frames, 12);
        assert_eq!(project.sounds()[0].source_frames, 12);
        assert_eq!(project.clip(1).unwrap().source, video("D:/a.mp4"));
        assert_eq!(project.clip(2).unwrap().source, video("D:/a.mp4"));
        assert_eq!(project.clip(3).unwrap().source, video("b.mp4"));
        assert_eq!(project.sounds()[0].path, "D:/a.mp4");

        let before = project.clone();
        assert!(project.relink_file("a.mp4", "c.mp4", 12).is_err());
        assert!(project.relink_file("b.mp4", " ", 12).is_err());
        assert!(project.relink_file("b.mp4", "c.mp4", 9).is_err());
        assert_eq!(project, before);
    }
}
