use std::collections::BTreeSet;
use std::fmt;
use std::ops::RangeInclusive;

use crate::{Clip, Project, SoundKind, SoundLayer, Source, TextLayer, limits};

/// Part of a project, with its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Project,
    Clip(u64),
    Text(u64),
    Sound(u64),
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project => f.write_str("Proje"),
            Self::Clip(id) => write!(f, "Klip {id}"),
            Self::Text(id) => write!(f, "Yazı {id}"),
            Self::Sound(id) => write!(f, "Ses {id}"),
        }
    }
}

/// Something that is not allowed. `Display` gives the Turkish message without the item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub item: Item,
    pub message: String,
}

impl Problem {
    pub(crate) fn new(item: Item, message: impl Into<String>) -> Self {
        Self {
            item,
            message: message.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

impl Project {
    /// Finds everything that is wrong. After an edit there is never anything to find.
    pub fn validate(&self) -> Result<(), Vec<Problem>> {
        let mut problems = Vec::new();
        let clips = self.clips.iter().map(|clip| Item::Clip(clip.id));
        let texts = self.texts.iter().map(|text| Item::Text(text.id));
        let sounds = self.sounds.iter().map(|sound| Item::Sound(sound.id));
        let mut seen = BTreeSet::new();
        for item in clips.chain(texts).chain(sounds) {
            let (Item::Clip(id) | Item::Text(id) | Item::Sound(id)) = item else {
                continue;
            };
            if !seen.insert(id) {
                problems.push(Problem::new(
                    item,
                    "Bu kimlik birden çok öğede kullanılmış.",
                ));
            }
            if id == 0 || id >= self.next_id {
                problems.push(Problem::new(
                    item,
                    format!(
                        "Kimlik 1 veya daha büyük ve sıradaki kimlikten ({}) küçük olmalı.",
                        self.next_id
                    ),
                ));
            }
        }
        problems.extend(self.clips.iter().flat_map(clip_problems));
        problems.extend(self.texts.iter().flat_map(text_problems));
        problems.extend(self.sounds.iter().flat_map(sound_problems));
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}

/// For edits, which stop at the first problem.
pub(crate) fn check(problems: Vec<Problem>) -> Result<(), Problem> {
    problems.into_iter().next().map_or(Ok(()), Err)
}

/// Collects the problems of one item.
struct Checker {
    item: Item,
    problems: Vec<Problem>,
}

impl Checker {
    fn new(item: Item) -> Self {
        Self {
            item,
            problems: Vec::new(),
        }
    }

    fn require(&mut self, is_ok: bool, message: impl FnOnce() -> String) {
        if !is_ok {
            self.problems.push(Problem::new(self.item, message()));
        }
    }

    /// NaN is in no range.
    fn number(&mut self, name: &str, value: f32, range: RangeInclusive<f32>) {
        self.require(range.contains(&value), || {
            format!(
                "{name} {} ile {} arasında olmalı; girilen değer: {value}.",
                range.start(),
                range.end()
            )
        });
    }

    fn source_range(&mut self, start: u32, end: u32, source_frames: u32) {
        self.require(source_frames > 0, || {
            "Kaynak boş: hiç karesi yok.".to_owned()
        });
        self.require(start < end, || {
            format!("En az bir kare kalmalı (başlangıç {start}, bitiş {end}).")
        });
        self.require(end <= source_frames, || {
            format!("Bitiş ({end}) kaynağın sonunu ({source_frames}) aşıyor.")
        });
    }

    fn path(&mut self, path: &str) {
        self.require(!path.trim().is_empty(), || "Dosya yolu boş.".to_owned());
    }

    fn max_chars(&mut self, name: &str, text: &str, max: usize) {
        let count = text.chars().count();
        self.require(count <= max, || {
            format!("{name} en çok {max} karakter olabilir; şu an {count}.")
        });
    }

    /// The last frame must have a number.
    fn timeline_range(&mut self, start: u64, length: u64) {
        self.require(start.checked_add(length).is_some(), || {
            "Çizelgede çok ileride.".to_owned()
        });
    }
}

pub(crate) fn clip_problems(clip: &Clip) -> Vec<Problem> {
    let mut checker = Checker::new(Item::Clip(clip.id));
    match &clip.source {
        Source::Simulation(config) => {
            for error in config.validate().err().unwrap_or_default() {
                checker.require(false, || error.to_string());
            }
        }
        Source::Video { path } => checker.path(path),
    }
    checker.source_range(clip.start, clip.end, clip.source_frames);
    checker.require(limits::SPEED.contains(&clip.speed), || {
        format!(
            "Hız %{} ile %{} arasında olmalı; girilen değer: %{}.",
            limits::SPEED.start(),
            limits::SPEED.end(),
            clip.speed
        )
    });
    checker.number("Ses düzeyi", clip.volume, limits::VOLUME);
    checker.number(
        "Kırpmanın yatay ortası",
        clip.crop.center.x,
        limits::CROP_CENTER,
    );
    checker.number(
        "Kırpmanın dikey ortası",
        clip.crop.center.y,
        limits::CROP_CENTER,
    );
    checker.number("Yakınlaştırma", clip.crop.zoom, limits::ZOOM);
    checker.problems
}

pub(crate) fn text_problems(text: &TextLayer) -> Vec<Problem> {
    let mut checker = Checker::new(Item::Text(text.id));
    checker.require(!text.text.trim().is_empty(), || "Yazı boş.".to_owned());
    checker.max_chars("Yazı", &text.text, limits::TEXT_MAX_CHARS);
    checker.require(text.length > 0, || {
        "Yazı en az bir kare görünmeli.".to_owned()
    });
    checker.timeline_range(text.start, text.length);
    checker.number("Yazının yatay yeri", text.center.x, limits::TEXT_X);
    checker.number("Yazının dikey yeri", text.center.y, limits::TEXT_Y);
    checker.number("Yazı boyutu", text.size, limits::TEXT_SIZE);
    checker.problems
}

pub(crate) fn sound_problems(sound: &SoundLayer) -> Vec<Problem> {
    let mut checker = Checker::new(Item::Sound(sound.id));
    checker.path(&sound.path);
    checker.source_range(sound.source_start, sound.source_end, sound.source_frames);
    checker.timeline_range(
        sound.start,
        sound.source_end.saturating_sub(sound.source_start).into(),
    );
    checker.number("Ses düzeyi", sound.volume, limits::VOLUME);
    checker.max_chars(
        "Konuşma metni",
        &sound.transcript,
        limits::TRANSCRIPT_MAX_CHARS,
    );
    checker.require(
        sound.kind == SoundKind::Voice || sound.transcript.is_empty(),
        || "Müziğin konuşma metni olamaz.".to_owned(),
    );
    checker.problems
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sekans_config::ProjectConfig;

    use super::*;

    fn project() -> Project {
        let mut project = Project::new("Deneme");
        let source = Source::Simulation(Arc::default());
        project.add_clip(0, source, 100).unwrap();
        project.add_text(TextLayer::new("a", 0, 5)).unwrap();
        project
            .add_sound(SoundLayer::new(SoundKind::Voice, "a.wav", 50, 0))
            .unwrap();
        project
    }

    /// Items and messages after breaking something.
    fn problems(change: impl FnOnce(&mut Project)) -> Vec<(Item, String)> {
        let mut project = project();
        assert_eq!(project.validate(), Ok(()));
        change(&mut project);
        let problems = project.validate().unwrap_err();
        problems
            .into_iter()
            .map(|problem| (problem.item, problem.message))
            .collect()
    }

    fn assert_problem(change: impl FnOnce(&mut Project), item: Item, part: &str) {
        let found = problems(change);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, item);
        assert!(found[0].1.contains(part), "{found:?}");
    }

    #[test]
    fn finds_bad_clips() {
        let bad = |change: fn(&mut Clip), part| {
            assert_problem(|p| change(&mut p.clips[0]), Item::Clip(1), part);
        };
        bad(|clip| clip.start = 100, "En az bir kare");
        bad(|clip| clip.end = 101, "kaynağın sonunu");
        bad(|clip| clip.speed = 24, "%25 ile %400");
        bad(|clip| clip.speed = 401, "%401");
        bad(|clip| clip.volume = f32::NAN, "Ses düzeyi 0 ile 2");
        bad(|clip| clip.volume = -0.1, "Ses düzeyi");
        bad(|clip| clip.crop.center.x = 1.1, "yatay ortası");
        bad(
            |clip| clip.crop.center.y = f32::NEG_INFINITY,
            "dikey ortası",
        );
        bad(|clip| clip.crop.zoom = 0.9, "Yakınlaştırma 1 ile 4");
        bad(
            |clip| clip.source = Source::Video { path: " ".into() },
            "Dosya yolu boş",
        );
        bad(
            |clip| {
                let mut config = ProjectConfig::default();
                config.sound.volume = 7.0;
                clip.source = Source::Simulation(config.into());
            },
            "7",
        );
    }

    #[test]
    fn finds_bad_texts() {
        let bad = |change: fn(&mut TextLayer), part| {
            assert_problem(|p| change(&mut p.texts[0]), Item::Text(2), part);
        };
        bad(|text| text.text = " \n".into(), "Yazı boş");
        bad(|text| text.text = "ş".repeat(501), "en çok 500");
        bad(|text| text.length = 0, "en az bir kare");
        bad(|text| text.start = u64::MAX, "çok ileride");
        bad(|text| text.center.x = f32::NAN, "yatay yeri");
        bad(|text| text.center.y = 1921.0, "dikey yeri");
        bad(|text| text.size = f32::INFINITY, "Yazı boyutu");
    }

    #[test]
    fn finds_bad_sounds() {
        let bad = |change: fn(&mut SoundLayer), part| {
            assert_problem(|p| change(&mut p.sounds[0]), Item::Sound(3), part);
        };
        bad(|sound| sound.path.clear(), "Dosya yolu boş");
        bad(|sound| sound.source_start = 50, "En az bir kare");
        bad(|sound| sound.source_end = 51, "kaynağın sonunu");
        bad(|sound| sound.start = u64::MAX - 49, "çok ileride");
        bad(|sound| sound.volume = 2.1, "Ses düzeyi");
        bad(|sound| sound.transcript = "a".repeat(5001), "en çok 5000");
        bad(
            |sound| {
                sound.kind = SoundKind::Music;
                sound.transcript = "a".into();
            },
            "Müziğin",
        );
    }

    #[test]
    fn finds_bad_ids() {
        assert_problem(|p| p.texts[0].id = 0, Item::Text(0), "Kimlik 1");
        assert_problem(
            |p| p.texts[0].id = 4,
            Item::Text(4),
            "sıradaki kimlikten (4)",
        );
        assert_problem(|p| p.texts[0].id = 1, Item::Text(1), "birden çok");
    }

    #[test]
    fn finds_all_problems_at_once() {
        let found = problems(|p| {
            p.clips[0].speed = 0;
            p.clips[0].volume = 3.0;
            p.clips[0].source_frames = 0;
            p.sounds[0].path.clear();
        });
        let items: Vec<_> = found.iter().map(|(item, _)| *item).collect();
        assert_eq!(
            items,
            [
                Item::Clip(1),
                Item::Clip(1),
                Item::Clip(1),
                Item::Clip(1),
                Item::Sound(3)
            ]
        );
    }

    #[test]
    fn the_largest_positions_are_valid() {
        let mut project = project();
        project.texts[0].start = u64::MAX - 5;
        project.sounds[0].start = u64::MAX - 50;
        project.clips[0].source_frames = u32::MAX;
        project.clips[0].end = u32::MAX;
        assert_eq!(project.validate(), Ok(()));
    }
}
