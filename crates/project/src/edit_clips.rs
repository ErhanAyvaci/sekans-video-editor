//! Editing the main track. An edit that fails changes nothing. Texts and sounds always stay where
//! they are.

use std::sync::Arc;

use sekans_config::ProjectConfig;

use crate::validate::{check, clip_problems};
use crate::{Clip, Crop, Item, Problem, Project, Source};

impl Project {
    /// Inserts the whole source as clip number `index` and returns the id of the clip.
    pub fn add_clip(
        &mut self,
        index: usize,
        source: Source,
        source_frames: u32,
    ) -> Result<u64, Problem> {
        self.insert_clip(
            index,
            Clip {
                id: 0,
                source,
                source_frames,
                start: 0,
                end: source_frames,
                speed: 100,
                volume: 1.0,
                muted: false,
                crop: Crop::default(),
            },
        )
    }

    pub fn remove_clip(&mut self, id: u64) -> Result<(), Problem> {
        let index = self.clip_index(id)?;
        self.clips.remove(index);
        Ok(())
    }

    /// Makes the clip number `index`, counted after the move.
    pub fn move_clip(&mut self, id: u64, index: usize) -> Result<(), Problem> {
        let from = self.clip_index(id)?;
        if index >= self.clips.len() {
            return Err(no_such_place(Item::Clip(id)));
        }
        let clip = self.clips.remove(from);
        self.clips.insert(index, clip);
        Ok(())
    }

    /// Cuts the clip that plays at `frame` of the timeline and returns the id of the second part.
    /// The first part keeps the id.
    ///
    /// The second part begins with the source frame that is seen at `frame`. A source frame cannot
    /// be divided, so with some speeds this is not exact:
    /// - Slow clips are cut where that source frame appears, up to 3 frames before `frame`. The
    ///   first part keeps at least one source frame.
    /// - From the cut on, the picture may be off by one source frame.
    /// - Both parts together may be one frame longer than before.
    ///
    /// At normal speed nothing changes at all.
    pub fn split_clip(&mut self, frame: u64) -> Result<u64, Problem> {
        let Some(at) = self.clip_at(frame) else {
            return Err(Problem::new(Item::Project, "Burada bölünecek klip yok."));
        };
        let id = at.clip.id;
        let cut = at.source_frame.max(at.clip.start + 1);
        if at.frame == 0 || cut >= at.clip.end {
            return Err(Problem::new(
                Item::Clip(id),
                "Klip burada bölünemez: iki tarafta da en az bir kare kalmalı.",
            ));
        }
        let mut second = at.clip.clone();
        second.start = cut;
        let index = self.clip_index(id)?;
        let new_id = self.insert_clip(index + 1, second)?;
        self.clips[index].end = cut;
        Ok(new_id)
    }

    /// Sets the source frames that are shown, from `start` up to but not including `end`.
    pub fn trim_clip(&mut self, id: u64, start: u32, end: u32) -> Result<(), Problem> {
        self.change_clip(id, |clip| {
            clip.start = start;
            clip.end = end;
        })
    }

    /// In percent of the normal speed.
    pub fn set_clip_speed(&mut self, id: u64, speed: u32) -> Result<(), Problem> {
        self.change_clip(id, |clip| clip.speed = speed)
    }

    pub fn set_clip_volume(&mut self, id: u64, volume: f32) -> Result<(), Problem> {
        self.change_clip(id, |clip| clip.volume = volume)
    }

    pub fn set_clip_muted(&mut self, id: u64, muted: bool) -> Result<(), Problem> {
        self.change_clip(id, |clip| clip.muted = muted)
    }

    pub fn set_clip_crop(&mut self, id: u64, crop: Crop) -> Result<(), Problem> {
        self.change_clip(id, |clip| clip.crop = crop)
    }

    /// Replaces the settings of a simulation, which now runs for `source_frames`. Other clips of
    /// the same simulation keep their settings.
    ///
    /// A clip that showed the end of the old run also shows the end of the new one. If the start
    /// does not fit any more, the clip keeps its length as far as possible.
    pub fn set_clip_simulation(
        &mut self,
        id: u64,
        config: Arc<ProjectConfig>,
        source_frames: u32,
    ) -> Result<(), Problem> {
        let index = self.clip_index(id)?;
        if !matches!(self.clips[index].source, Source::Simulation(_)) {
            return Err(Problem::new(
                Item::Clip(id),
                "Bu klip bir simülasyon değil.",
            ));
        }
        self.change_clip(id, |clip| {
            let length = clip.end - clip.start;
            if clip.end == clip.source_frames || clip.end > source_frames {
                clip.end = source_frames;
            }
            if clip.start >= clip.end {
                clip.start = clip.end.saturating_sub(length);
            }
            clip.source_frames = source_frames;
            clip.source = Source::Simulation(config);
        })
    }

    /// Shows the source frames from `start` up to `end` again at `speed`, right after the clip.
    /// They do not have to be part of the clip. Returns the id of the new clip.
    pub fn add_replay(
        &mut self,
        id: u64,
        start: u32,
        end: u32,
        speed: u32,
    ) -> Result<u64, Problem> {
        let index = self.clip_index(id)?;
        let replay = Clip {
            start,
            end,
            speed,
            ..self.clips[index].clone()
        };
        self.insert_clip(index + 1, replay)
    }

    fn clip_index(&self, id: u64) -> Result<usize, Problem> {
        self.clips
            .iter()
            .position(|clip| clip.id == id)
            .ok_or_else(|| Problem::new(Item::Clip(id), "Bu klip artık yok."))
    }

    /// Gives the clip a new id.
    fn insert_clip(&mut self, index: usize, mut clip: Clip) -> Result<u64, Problem> {
        if index > self.clips.len() {
            return Err(no_such_place(Item::Project));
        }
        check(clip_problems(&clip))?;
        clip.id = self.take_id()?;
        let id = clip.id;
        self.clips.insert(index, clip);
        Ok(id)
    }

    fn change_clip(&mut self, id: u64, change: impl FnOnce(&mut Clip)) -> Result<(), Problem> {
        let index = self.clip_index(id)?;
        let mut clip = self.clips[index].clone();
        change(&mut clip);
        check(clip_problems(&clip))?;
        self.clips[index] = clip;
        Ok(())
    }

    /// Changes the project, so it comes after all checks.
    pub(crate) fn take_id(&mut self) -> Result<u64, Problem> {
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .ok_or_else(|| Problem::new(Item::Project, "Projeye yeni öğe eklenemiyor."))?;
        Ok(id)
    }
}

fn no_such_place(item: Item) -> Problem {
    Problem::new(item, "Çizelgede böyle bir sıra yok.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextLayer;

    fn video(path: &str) -> Source {
        Source::Video {
            path: path.to_owned(),
        }
    }

    fn ids(project: &Project) -> Vec<u64> {
        project.clips().iter().map(|clip| clip.id).collect()
    }

    /// One video clip with the id 1.
    fn single(start: u32, end: u32, speed: u32) -> Project {
        let mut project = Project::new("");
        project.add_clip(0, video("a.mp4"), end + 10).unwrap();
        project.trim_clip(1, start, end).unwrap();
        project.set_clip_speed(1, speed).unwrap();
        project
    }

    fn shown(project: &Project) -> Vec<u32> {
        (0..project.duration())
            .map(|frame| project.clip_at(frame).unwrap().source_frame)
            .collect()
    }

    /// The edit fails with this message and leaves the project alone.
    fn assert_refused<T: std::fmt::Debug>(
        project: &mut Project,
        part: &str,
        edit: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) {
        let before = project.clone();
        let problem = edit(project).unwrap_err();
        assert!(problem.message.contains(part), "{problem:?}");
        assert_eq!(*project, before);
    }

    #[test]
    fn clips_are_added_removed_and_moved() {
        let mut project = Project::new("");
        assert_eq!(project.add_clip(0, video("a"), 1), Ok(1));
        assert_eq!(project.add_clip(0, video("b"), 2), Ok(2));
        assert_eq!(project.add_clip(1, video("c"), 3), Ok(3));
        assert_eq!(ids(&project), [2, 3, 1]);
        project.move_clip(2, 2).unwrap();
        assert_eq!(ids(&project), [3, 1, 2]);
        project.move_clip(2, 0).unwrap();
        assert_eq!(ids(&project), [2, 3, 1]);
        project.remove_clip(1).unwrap();
        assert_eq!(ids(&project), [2, 3]);
        // The id of the removed clip does not come back.
        assert_eq!(project.add_clip(2, video("d"), 1), Ok(4));

        assert_refused(&mut project, "sıra yok", |p| p.add_clip(4, video("e"), 1));
        assert_refused(&mut project, "hiç karesi yok", |p| {
            p.add_clip(0, video("e"), 0)
        });
        assert_refused(&mut project, "Dosya yolu", |p| p.add_clip(0, video(""), 1));
        assert_refused(&mut project, "sıra yok", |p| p.move_clip(2, 3));
        assert_refused(&mut project, "artık yok", |p| p.move_clip(1, 0));
        assert_refused(&mut project, "artık yok", |p| p.remove_clip(1));
    }

    #[test]
    fn a_project_without_free_ids_takes_no_more_items() {
        let mut project = Project::new("");
        project.next_id = u64::MAX - 1;
        assert_eq!(project.add_clip(0, video("a"), 9), Ok(u64::MAX - 1));
        assert_eq!(project.validate(), Ok(()));
        assert_refused(&mut project, "eklenemiyor", |p| p.split_clip(4));
        assert_refused(&mut project, "eklenemiyor", |p| {
            p.add_text(TextLayer::new("a", 0, 1))
        });
    }

    #[test]
    fn simple_settings_are_changed() {
        let mut project = single(0, 20, 100);
        let crop = Crop {
            center: crate::Point { x: 0.2, y: 1.0 },
            zoom: 2.5,
        };
        project.set_clip_volume(1, 0.3).unwrap();
        project.set_clip_muted(1, true).unwrap();
        project.set_clip_crop(1, crop).unwrap();
        project.set_clip_speed(1, 400).unwrap();
        let clip = project.clip(1).unwrap();
        assert_eq!((clip.volume, clip.muted, clip.crop), (0.3, true, crop));
        assert_eq!((clip.speed, project.duration()), (400, 5));

        assert_refused(&mut project, "Hız", |p| p.set_clip_speed(1, 0));
        assert_refused(&mut project, "Ses düzeyi", |p| {
            p.set_clip_volume(1, f32::NAN)
        });
        assert_refused(&mut project, "Yakınlaştırma", |p| {
            let zoom = f32::NAN;
            p.set_clip_crop(1, Crop { zoom, ..crop })
        });
        assert_refused(&mut project, "artık yok", |p| p.set_clip_muted(2, true));
    }

    #[test]
    fn trimming_can_be_undone_by_trimming_back() {
        let mut project = single(5, 15, 100);
        project.trim_clip(1, 14, 15).unwrap();
        assert_eq!(shown(&project), [14]);
        project.trim_clip(1, 0, 25).unwrap();
        assert_eq!(project.duration(), 25);
        assert_refused(&mut project, "En az bir kare", |p| p.trim_clip(1, 7, 7));
        assert_refused(&mut project, "En az bir kare", |p| p.trim_clip(1, 8, 7));
        assert_refused(&mut project, "kaynağın sonunu", |p| p.trim_clip(1, 0, 26));
    }

    #[test]
    fn splitting_at_normal_speed_changes_no_frame() {
        for at in 1..10 {
            let mut project = single(5, 15, 100);
            project.set_clip_volume(1, 0.5).unwrap();
            let before = shown(&project);
            assert_eq!(project.split_clip(at), Ok(2));
            assert_eq!(shown(&project), before);
            assert_eq!(ids(&project), [1, 2]);
            assert_eq!(project.clips()[0].length(), at);
            assert_eq!(project.clips()[1].volume, 0.5);
        }
    }

    #[test]
    fn splitting_at_any_speed_is_off_by_one_source_frame_at_most() {
        for speed in 25..=400 {
            for frames in 1..=24 {
                let project = single(5, 5 + frames, speed);
                let before = shown(&project);
                for at in 1..project.duration() {
                    let mut split = project.clone();
                    if split.split_clip(at).is_err() {
                        assert_eq!(frames, 1, "{speed} {at}");
                        assert_eq!(split, project);
                        continue;
                    }
                    let place = format!("speed {speed}, {frames} frames, cut at {at}");
                    let after = shown(&split);
                    let cut = split.clips()[0].length();
                    let extra = after.len() - before.len();
                    assert!(extra <= 1, "{place}");
                    assert_eq!(after[..cut as usize], before[..cut as usize], "{place}");
                    for (new, old) in after.iter().zip(&before) {
                        assert!(new.abs_diff(*old) <= 1, "{place}");
                    }
                    if speed >= 100 {
                        assert_eq!(cut, at, "{place}");
                    } else {
                        assert!(cut.abs_diff(at) <= 3, "{place}");
                    }
                    if before[at as usize] > 5 {
                        assert_eq!(split.clips()[1].start, before[at as usize], "{place}");
                        assert!(cut <= at, "{place}");
                    }
                }
            }
        }
    }

    #[test]
    fn splitting_needs_a_frame_on_both_sides() {
        let mut project = single(0, 1, 25);
        assert_refused(&mut project, "bölünemez", |p| p.split_clip(2));
        let mut project = single(0, 5, 100);
        assert_refused(&mut project, "bölünemez", |p| p.split_clip(0));
        assert_refused(&mut project, "bölünecek klip yok", |p| p.split_clip(5));
        assert_refused(&mut project, "bölünecek klip yok", |p| {
            p.split_clip(u64::MAX)
        });
    }

    #[test]
    fn splitting_cuts_only_the_clip_under_the_frame() {
        let mut project = single(0, 10, 100);
        project.add_clip(1, video("b"), 10).unwrap();
        project.add_clip(2, video("c"), 10).unwrap();
        assert_eq!(project.split_clip(14), Ok(4));
        assert_eq!(ids(&project), [1, 2, 4, 3]);
        assert_eq!(project.clip(2).unwrap().end, 4);
        assert_eq!(project.duration(), 30);
    }

    #[test]
    fn a_huge_clip_can_be_split() {
        let mut project = Project::new("");
        project.add_clip(0, video("a"), u32::MAX).unwrap();
        project.set_clip_speed(1, 25).unwrap();
        let last = project.duration() - 1;
        assert_eq!(project.split_clip(last), Ok(2));
        assert_eq!(project.clips()[1].start, u32::MAX - 1);
        assert_eq!(project.duration(), last + 1);
    }

    #[test]
    fn new_simulation_settings_fit_the_range() {
        /// Range after a run of 600 frames becomes one of `new` frames.
        fn fitted(start: u32, end: u32, new: u32) -> (u32, u32) {
            let mut project = Project::new("");
            let source = Source::Simulation(Arc::default());
            project.add_clip(0, source, 600).unwrap();
            project.trim_clip(1, start, end).unwrap();
            let config = Arc::new(ProjectConfig {
                seed: 99,
                ..ProjectConfig::default()
            });
            project.set_clip_simulation(1, config.clone(), new).unwrap();
            let clip = project.clip(1).unwrap();
            assert_eq!(clip.source, Source::Simulation(config));
            assert_eq!(clip.source_frames, new);
            (clip.start, clip.end)
        }
        assert_eq!(fitted(0, 600, 900), (0, 900));
        assert_eq!(fitted(0, 600, 300), (0, 300));
        assert_eq!(fitted(100, 200, 900), (100, 200));
        assert_eq!(fitted(100, 200, 150), (100, 150));
        assert_eq!(fitted(400, 500, 300), (200, 300));
        assert_eq!(fitted(500, 600, 550), (500, 550));
        assert_eq!(fitted(500, 600, 300), (200, 300));
        assert_eq!(fitted(100, 600, 1), (0, 1));
    }

    #[test]
    fn bad_simulation_settings_are_refused() {
        let mut project = Project::new("");
        let source = Source::Simulation(Arc::default());
        project.add_clip(0, source, 600).unwrap();
        project.add_clip(1, video("a"), 600).unwrap();
        assert_refused(&mut project, "hiç karesi yok", |p| {
            p.set_clip_simulation(1, Arc::default(), 0)
        });
        assert_refused(&mut project, "değil", |p| {
            p.set_clip_simulation(2, Arc::default(), 60)
        });
        assert_refused(&mut project, "", |p| {
            let mut config = ProjectConfig::default();
            config.sound.volume = f32::NAN;
            p.set_clip_simulation(1, config.into(), 60)
        });
    }

    #[test]
    fn a_replay_follows_its_clip() {
        let mut project = single(0, 100, 100);
        project.add_clip(1, video("b"), 10).unwrap();
        assert_eq!(project.add_replay(1, 90, 110, 50), Ok(3));
        assert_eq!(ids(&project), [1, 3, 2]);
        let replay = project.clip(3).unwrap();
        assert_eq!(replay.source, video("a.mp4"));
        assert_eq!((replay.start, replay.end, replay.length()), (90, 110, 40));
        assert_eq!(project.clip(1).unwrap().length(), 100);

        assert_refused(&mut project, "kaynağın sonunu", |p| {
            p.add_replay(1, 90, 111, 50)
        });
        assert_refused(&mut project, "En az bir kare", |p| {
            p.add_replay(1, 90, 90, 50)
        });
        assert_refused(&mut project, "Hız", |p| p.add_replay(1, 90, 100, 10));
        assert_refused(&mut project, "artık yok", |p| p.add_replay(9, 90, 100, 50));
    }

    #[test]
    fn texts_and_sounds_stay_in_place() {
        let mut project = single(0, 100, 100);
        project.add_text(TextLayer::new("a", 50, 10)).unwrap();
        let sound = crate::SoundLayer::new(crate::SoundKind::Music, "a.mp3", 90, 40);
        project.add_sound(sound).unwrap();
        let before = project.clone();
        project.split_clip(30).unwrap();
        project.set_clip_speed(1, 300).unwrap();
        project.remove_clip(1).unwrap();
        assert_eq!(project.texts(), before.texts());
        assert_eq!(project.sounds(), before.sounds());
    }
}
