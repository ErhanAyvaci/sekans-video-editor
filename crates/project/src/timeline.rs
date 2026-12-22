//! Which frame shows what. The only place that turns clip frames into source frames.

use std::ops::Range;

use crate::{Clip, Project, SoundKind, SoundLayer, TextLayer};

/// What the main track shows in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipFrame<'a> {
    pub clip: &'a Clip,
    /// Frames since the clip started.
    pub frame: u64,
    pub source_frame: u32,
}

/// The audible part of a sound.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundSpan<'a> {
    pub sound: &'a SoundLayer,
    /// On the timeline.
    pub frames: Range<u64>,
    /// In the file, as long as `frames`.
    pub source: Range<u32>,
}

/// Something that is read or said in the video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLine<'a> {
    pub frames: Range<u64>,
    pub text: &'a str,
    /// Said by a voice, not shown.
    pub spoken: bool,
}

impl Clip {
    /// Frames on the timeline, at least 1: until the next frame would lie behind the source range.
    /// Every source frame gets its full time, also the last one of a slow clip.
    pub fn length(&self) -> u64 {
        let source = u64::from(self.end.saturating_sub(self.start));
        (source * 100).div_ceil(u64::from(self.speed.max(1))).max(1)
    }

    /// Source frame shown in frame `frame` of the clip. Behind the end it stays on the last one.
    pub fn source_frame(&self, frame: u64) -> u32 {
        let offset = frame.min(self.length() - 1) * u64::from(self.speed) / 100;
        // Below 2^32 for a valid clip.
        let offset = u32::try_from(offset).unwrap_or(u32::MAX);
        self.start.saturating_add(offset)
    }
}

impl TextLayer {
    /// On the timeline, also beyond the end of the video.
    pub fn frames(&self) -> Range<u64> {
        self.start..self.start.saturating_add(self.length)
    }
}

impl SoundLayer {
    /// On the timeline, also beyond the end of the video.
    pub fn frames(&self) -> Range<u64> {
        let length = self.source_end.saturating_sub(self.source_start);
        self.start..self.start.saturating_add(length.into())
    }
}

impl Project {
    /// Length of the video in frames: all clips together.
    pub fn duration(&self) -> u64 {
        self.clips.iter().map(Clip::length).sum()
    }

    /// Every clip with its first frame on the timeline.
    pub fn clip_starts(&self) -> impl Iterator<Item = (u64, &Clip)> {
        self.clips.iter().scan(0, |next, clip| {
            let start = *next;
            *next += clip.length();
            Some((start, clip))
        })
    }

    /// `None` from the end of the video on.
    pub fn clip_at(&self, frame: u64) -> Option<ClipFrame<'_>> {
        self.clip_starts().find_map(|(start, clip)| {
            let frame = frame.checked_sub(start)?;
            (frame < clip.length()).then(|| ClipFrame {
                clip,
                frame,
                source_frame: clip.source_frame(frame),
            })
        })
    }

    /// Visible texts from back to front, each with the frames since it started.
    pub fn texts_at(&self, frame: u64) -> impl Iterator<Item = (&TextLayer, u64)> {
        let in_video = frame < self.duration();
        self.texts
            .iter()
            .filter(move |text| in_video && text.frames().contains(&frame))
            .map(move |text| (text, frame - text.start))
    }

    /// Sounds that are heard, cut off at the end of the video.
    pub fn sound_spans(&self) -> impl Iterator<Item = SoundSpan<'_>> {
        let duration = self.duration();
        self.sounds.iter().filter_map(move |sound| {
            let frames = cut(sound.frames(), duration)?;
            // At most the length of the file.
            let length = (frames.end - frames.start) as u32;
            Some(SoundSpan {
                sound,
                frames,
                source: sound.source_start..sound.source_start + length,
            })
        })
    }

    /// Texts and spoken words that are heard, in the order they start, cut off at the end of the
    /// video.
    pub fn script_lines(&self) -> Vec<ScriptLine<'_>> {
        let duration = self.duration();
        let texts = self
            .texts
            .iter()
            .map(|text| (text.frames(), text.text.as_str(), false));
        let voices = self
            .sounds
            .iter()
            .filter(|sound| sound.kind == SoundKind::Voice && sound.volume > 0.0)
            .filter(|sound| !sound.transcript.trim().is_empty())
            .map(|sound| (sound.frames(), sound.transcript.as_str(), true));
        let mut lines: Vec<_> = texts
            .chain(voices)
            .filter_map(|(frames, text, spoken)| {
                let frames = cut(frames, duration)?;
                Some(ScriptLine {
                    frames,
                    text,
                    spoken,
                })
            })
            .collect();
        lines.sort_by_key(|line| (line.frames.start, line.frames.end));
        lines
    }
}

/// The part before `duration`, if there is any.
fn cut(frames: Range<u64>, duration: u64) -> Option<Range<u64>> {
    let end = frames.end.min(duration);
    (frames.start < end).then_some(frames.start..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Crop, Source};

    fn clip(start: u32, end: u32, speed: u32) -> Clip {
        Clip {
            id: 1,
            source: Source::Video {
                path: "a.mp4".to_owned(),
            },
            source_frames: end,
            start,
            end,
            speed,
            volume: 1.0,
            muted: false,
            crop: Crop::default(),
        }
    }

    fn shown(clip: &Clip) -> Vec<u32> {
        (0..clip.length()).map(|n| clip.source_frame(n)).collect()
    }

    /// Clips of 10, 20 (at half speed) and 5 frames.
    fn project() -> Project {
        let mut project = Project::new("Deneme");
        for (index, frames) in [10, 10, 5].into_iter().enumerate() {
            let source = Source::Video {
                path: "a.mp4".to_owned(),
            };
            project.add_clip(index, source, frames).unwrap();
        }
        project.set_clip_speed(2, 50).unwrap();
        project
    }

    #[test]
    fn speed_repeats_or_skips_source_frames() {
        assert_eq!(shown(&clip(5, 8, 100)), [5, 6, 7]);
        assert_eq!(shown(&clip(5, 8, 50)), [5, 5, 6, 6, 7, 7]);
        assert_eq!(shown(&clip(5, 8, 25)).len(), 12);
        assert_eq!(shown(&clip(0, 4, 200)), [0, 2]);
        assert_eq!(shown(&clip(0, 5, 200)), [0, 2, 4]);
        assert_eq!(shown(&clip(0, 3, 150)), [0, 1]);
        assert_eq!(shown(&clip(7, 8, 400)), [7]);
    }

    #[test]
    fn every_clip_stays_in_its_range_and_uses_it_up() {
        for speed in 25..=400 {
            for frames in 1..=40 {
                let clip = clip(3, 3 + frames, speed);
                let shown = shown(&clip);
                assert_eq!(shown[0], 3);
                assert!(shown.iter().all(|&frame| frame < clip.end));
                let next = clip.length() * u64::from(speed) / 100;
                assert!(next >= u64::from(frames), "{speed} {frames}");
                if speed <= 100 {
                    let mut different = shown.clone();
                    different.dedup();
                    assert_eq!(different, (3..clip.end).collect::<Vec<_>>());
                }
            }
        }
    }

    #[test]
    fn extreme_clips_do_not_overflow() {
        let long = clip(0, u32::MAX, 25);
        assert_eq!(long.length(), u64::from(u32::MAX) * 4);
        assert_eq!(long.source_frame(u64::MAX), u32::MAX - 1);
        let fast = clip(u32::MAX - 1, u32::MAX, 400);
        assert_eq!(shown(&fast), [u32::MAX - 1]);
        // Not valid, but it must not panic either.
        assert_eq!(clip(5, 5, 0).length(), 1);
        assert_eq!(clip(9, 5, 100).source_frame(3), 9);
        assert!(clip(0, u32::MAX, u32::MAX).source_frame(u64::MAX) < u32::MAX);
    }

    #[test]
    fn clips_follow_each_other_without_gaps() {
        let project = project();
        assert_eq!(project.duration(), 35);
        let starts: Vec<_> = project
            .clip_starts()
            .map(|(at, clip)| (at, clip.id))
            .collect();
        assert_eq!(starts, [(0, 1), (10, 2), (30, 3)]);

        let at = |frame| {
            let found = project.clip_at(frame)?;
            Some((found.clip.id, found.frame, found.source_frame))
        };
        assert_eq!(at(0), Some((1, 0, 0)));
        assert_eq!(at(9), Some((1, 9, 9)));
        assert_eq!(at(10), Some((2, 0, 0)));
        assert_eq!(at(29), Some((2, 19, 9)));
        assert_eq!(at(34), Some((3, 4, 4)));
        assert_eq!(at(35), None);
        assert_eq!(at(u64::MAX), None);
    }

    #[test]
    fn an_empty_project_shows_nothing() {
        let mut project = Project::new("");
        project.add_text(TextLayer::new("a", 0, 5)).unwrap();
        assert_eq!(project.duration(), 0);
        assert_eq!(project.clip_at(0), None);
        assert_eq!(project.texts_at(0).count(), 0);
        assert!(project.script_lines().is_empty());
    }

    #[test]
    fn texts_are_visible_in_their_frames_only() {
        let mut project = project();
        project.add_text(TextLayer::new("a", 5, 3)).unwrap();
        project.add_text(TextLayer::new("b", 7, 100)).unwrap();
        let at = |frame| -> Vec<_> {
            project
                .texts_at(frame)
                .map(|(text, frame)| (text.text.as_str(), frame))
                .collect()
        };
        assert_eq!(at(4), []);
        assert_eq!(at(5), [("a", 0)]);
        assert_eq!(at(7), [("a", 2), ("b", 0)]);
        assert_eq!(at(8), [("b", 1)]);
        assert_eq!(at(34), [("b", 27)]);
        assert_eq!(at(35), []);
    }

    #[test]
    fn sounds_end_with_the_video() {
        let mut project = project();
        let mut sound = SoundLayer::new(SoundKind::Music, "a.mp3", 100, 20);
        sound.source_start = 40;
        project.add_sound(sound).unwrap();
        project
            .add_sound(SoundLayer::new(SoundKind::Music, "b.mp3", 4, 2))
            .unwrap();
        project
            .add_sound(SoundLayer::new(SoundKind::Music, "c.mp3", 4, 35))
            .unwrap();
        let spans: Vec<_> = project
            .sound_spans()
            .map(|span| (span.sound.path.as_str(), span.frames, span.source))
            .collect();
        assert_eq!(spans, [("a.mp3", 20..35, 40..55), ("b.mp3", 2..6, 0..4)]);
    }

    #[test]
    fn the_script_has_texts_and_voices_in_order() {
        let mut project = project();
        project.add_text(TextLayer::new("son", 30, 50)).unwrap();
        project.add_text(TextLayer::new("ilk", 0, 5)).unwrap();
        project.add_text(TextLayer::new("geç", 35, 5)).unwrap();
        let mut voice = SoundLayer::new(SoundKind::Voice, "a.wav", 8, 3);
        project.add_sound(voice.clone()).unwrap();
        voice.transcript = "Merhaba".to_owned();
        project.add_sound(voice.clone()).unwrap();
        // Nobody hears this one.
        (voice.transcript, voice.volume) = ("Sessiz".to_owned(), 0.0);
        project.add_sound(voice).unwrap();
        let lines: Vec<_> = project
            .script_lines()
            .into_iter()
            .map(|line| (line.frames, line.text, line.spoken))
            .collect();
        assert_eq!(
            lines,
            [
                (0..5, "ilk", false),
                (3..11, "Merhaba", true),
                (30..35, "son", false)
            ]
        );
    }
}
