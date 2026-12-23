//! Thousands of random edits with fixed seeds.

use std::sync::Arc;

use sekans_config::ProjectConfig;

use crate::{
    Animation, AnimationKind, Crop, History, Point, Problem, Project, SoundKind, SoundLayer,
    Source, TextLayer, TextStyle,
};

/// SplitMix64.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    /// Mostly small, sometimes at the edge of what fits.
    fn frames(&mut self) -> u32 {
        match self.below(20) {
            0 => 0,
            1 => 1,
            2 => u32::MAX - self.below(3) as u32,
            _ => self.below(1000) as u32,
        }
    }

    fn position(&mut self) -> u64 {
        match self.below(20) {
            0 => u64::MAX - self.below(2000),
            _ => self.below(5000),
        }
    }

    /// Mostly between 0 and `max`.
    fn number(&mut self, max: f32) -> f32 {
        match self.below(30) {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -1.0,
            _ => self.below(1001) as f32 / 1000.0 * max,
        }
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }

    /// Usually the id of an item that exists.
    fn id(&mut self, ids: impl Iterator<Item = u64>) -> u64 {
        let ids: Vec<_> = ids.collect();
        if ids.is_empty() || self.below(20) == 0 {
            self.below(50)
        } else {
            self.pick(&ids)
        }
    }

    fn point(&mut self, width: f32, height: f32) -> Point {
        Point {
            x: self.number(width),
            y: self.number(height),
        }
    }

    fn config(&mut self) -> Arc<ProjectConfig> {
        let mut config = ProjectConfig {
            seed: self.next(),
            ..ProjectConfig::default()
        };
        config.sound.volume = self.number(1.0);
        config.into()
    }

    fn path(&mut self) -> String {
        self.pick(&["a.mp4", "b.mp4", "c.mp4", "d.wav", ""])
            .to_owned()
    }

    fn animation(&mut self) -> Animation {
        Animation {
            kind: self.pick(&AnimationKind::ALL),
            frames: self.frames(),
        }
    }

    fn text(&mut self, id: u64) -> TextLayer {
        TextLayer {
            id,
            text: self.pick(&["Bir", "İki\nsatır", "🎱", ""]).to_owned(),
            start: self.position(),
            length: self.frames().into(),
            center: self.point(1080.0, 1920.0),
            size: self.number(400.0),
            style: self.pick(&TextStyle::ALL),
            boxed: self.pick(&[false, true]),
            enter: self.animation(),
            exit: self.animation(),
        }
    }

    fn sound(&mut self, id: u64) -> SoundLayer {
        let source_frames = self.frames();
        SoundLayer {
            id,
            source_start: self.frames().min(source_frames / 2),
            volume: self.number(2.0),
            fade_in: self.frames(),
            fade_out: self.frames(),
            transcript: self.pick(&["", "Merhaba"]).to_owned(),
            ..SoundLayer::new(
                self.pick(&SoundKind::ALL),
                self.path(),
                source_frames,
                self.position(),
            )
        }
    }

    fn edit(&mut self, project: &mut Project) -> Result<(), Problem> {
        let count = project.clips().len();
        let place = self.below(count as u64 + 2) as usize;
        let clip = self.id(project.clips().iter().map(|clip| clip.id));
        let text = self.id(project.texts().iter().map(|text| text.id));
        let sound = self.id(project.sounds().iter().map(|sound| sound.id));
        // Keeps the project from growing without end.
        let is_full = count + project.texts().len() + project.sounds().len() > 30;
        match self.below(if is_full { 17 } else { 24 }) {
            0 | 1 => project.remove_clip(clip),
            2 => project.move_clip(clip, place),
            3 => project.trim_clip(clip, self.frames(), self.frames()),
            4 => project.set_clip_speed(clip, self.below(450) as u32),
            5 => project.set_clip_volume(clip, self.number(2.0)),
            6 => project.set_clip_muted(clip, self.below(2) == 0),
            7 => {
                let crop = Crop {
                    center: self.point(1.0, 1.0),
                    zoom: self.number(3.0) + 1.0,
                };
                project.set_clip_crop(clip, crop)
            }
            8 => project.set_clip_simulation(clip, self.config(), self.frames()),
            9 => project.replace_text(self.text(text)),
            10 => project.move_text(text, self.position()),
            11 | 12 => project.remove_text(text),
            13 => project.replace_sound(self.sound(sound)),
            14 => project.move_sound(sound, self.position()),
            15 => project.remove_sound(sound),
            16 => {
                let (old, new) = (self.path(), self.path());
                project.relink_file(&old, &new, self.frames()).map(drop)
            }
            17 => {
                let source = Source::Video { path: self.path() };
                project.add_clip(place, source, self.frames()).map(drop)
            }
            18 => {
                let source = Source::Simulation(self.config());
                project.add_clip(place, source, self.frames()).map(drop)
            }
            19 | 20 => {
                let frame = self.below(project.duration().saturating_add(2));
                project.split_clip(frame).map(drop)
            }
            21 => {
                let (start, end) = (self.frames(), self.frames());
                let speed = self.below(110) as u32;
                project.add_replay(clip, start, end, speed).map(drop)
            }
            22 => project.add_text(self.text(0)).map(drop),
            _ => project.add_sound(self.sound(0)).map(drop),
        }
    }

    /// Asks everything at a random place and checks that the answers fit together.
    fn query(&mut self, project: &Project) {
        let duration = project.duration();
        for frame in [self.below(duration + 1), duration, self.position()] {
            let at = project.clip_at(frame);
            assert_eq!(at.is_some(), frame < duration);
            if let Some(at) = at {
                assert!((at.clip.start..at.clip.end).contains(&at.source_frame));
            }
            for (text, local) in project.texts_at(frame) {
                assert!(local < text.length && frame < duration);
            }
        }
        for span in project.sound_spans() {
            assert!(span.frames.end <= duration);
            assert!(span.source.end <= span.sound.source_end);
            assert_eq!(
                span.frames.end - span.frames.start,
                u64::from(span.source.end - span.source.start)
            );
        }
        let lines = project.script_lines();
        assert!(lines.is_sorted_by_key(|line| line.frames.start));
        assert!(lines.iter().all(|line| line.frames.end <= duration));
    }
}

#[test]
fn random_edits_keep_the_project_valid_and_can_be_undone() {
    for seed in 1..=3 {
        let mut random = Random(seed);
        let first = Project::new("Rastgele");
        let mut history = History::without_limit(first.clone());
        let mut done = 0;
        for step in 0..4000 {
            let before = history.project().clone();
            let result = match random.below(12) {
                0 => {
                    history.undo();
                    Ok(())
                }
                1 => {
                    history.redo();
                    Ok(())
                }
                2..=4 => history.drag("a", |project| random.edit(project)),
                _ => history.edit(|project| random.edit(project)),
            };
            let project = history.project();
            match result {
                Ok(()) => done += 1,
                Err(_) => assert_eq!(*project, before, "seed {seed}, step {step}"),
            }
            assert_eq!(project.validate(), Ok(()), "seed {seed}, step {step}");
            random.query(project);
            if step % 50 == 0 {
                let json = project.to_json().unwrap();
                assert_eq!(Project::from_json(&json).as_ref(), Ok(project));
            }
        }
        assert!(done > 2000, "only {done} edits worked");

        while history.redo() {}
        let last = history.project().clone();
        while history.undo() {}
        assert_eq!(*history.project(), first);
        while history.redo() {}
        assert_eq!(*history.project(), last);
    }
}

/// Without the history, a failing edit must not leave anything behind either.
#[test]
fn failed_edits_leave_no_trace() {
    let mut random = Random(77);
    let mut project = Project::new("");
    let mut failed = 0;
    for step in 0..4000 {
        let before = project.clone();
        if random.edit(&mut project).is_err() {
            failed += 1;
            assert_eq!(project, before, "step {step}");
        }
    }
    assert!(failed > 200, "only {failed} edits failed");
}
