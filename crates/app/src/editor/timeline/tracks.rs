//! Which row every item of the project lies in.

use std::ops::Range;

use eframe::egui::Color32;
use sekans_project::{Item, Project, SoundKind, SoundLayer, TextLayer};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Video,
    Text,
    Music,
    Voice,
}

impl Track {
    pub const ALL: [Self; 4] = [Self::Video, Self::Text, Self::Music, Self::Voice];

    pub fn name(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Text => "Yazı",
            Self::Music => "Müzik",
            Self::Voice => "Konuşma",
        }
    }

    /// Fill of its items.
    pub fn color(self) -> Color32 {
        match self {
            Self::Video => theme::VIDEO,
            Self::Text => theme::TEXTS,
            Self::Music => theme::MUSIC,
            Self::Voice => theme::VOICE,
        }
    }

    /// Height of one row, in points.
    pub fn row(self) -> f32 {
        match self {
            Self::Video => 40.0,
            _ => 24.0,
        }
    }
}

/// Space between two rows.
const GAP: f32 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub item: Item,
    pub track: Track,
    pub frames: Range<u64>,
    /// Top and bottom, from the top of the first track.
    pub y: Range<f32>,
}

pub struct Tracks {
    /// In the order of the project.
    pub items: Vec<Placed>,
    /// Top and bottom of every track, in the order of [`Track::ALL`].
    pub tracks: [Range<f32>; 4],
}

impl Tracks {
    pub fn new(project: &Project) -> Self {
        let sounds = |kind: SoundKind| {
            let sounds = project.sounds().iter();
            sounds
                .filter(move |sound| sound.kind == kind)
                .map(|sound| (Item::Sound(sound.id), SoundLayer::frames(sound)))
                .collect::<Vec<_>>()
        };
        let mut items = Vec::new();
        let mut top = 0.0;
        let tracks = Track::ALL.map(|track| {
            let found = match track {
                Track::Video => project
                    .clip_starts()
                    .map(|(start, clip)| (Item::Clip(clip.id), start..start + clip.length()))
                    .collect(),
                Track::Text => project
                    .texts()
                    .iter()
                    .map(|text| (Item::Text(text.id), TextLayer::frames(text)))
                    .collect(),
                Track::Music => sounds(SoundKind::Music),
                Track::Voice => sounds(SoundKind::Voice),
            };
            // Each item goes into the first row where it has room.
            let mut rows: Vec<Vec<Range<u64>>> = vec![Vec::new()];
            let step = track.row() + GAP;
            for (item, frames) in found {
                let has_room = |row: &Vec<Range<u64>>| {
                    row.iter()
                        .all(|other| other.end <= frames.start || frames.end <= other.start)
                };
                let row = rows.iter().position(has_room).unwrap_or_else(|| {
                    rows.push(Vec::new());
                    rows.len() - 1
                });
                rows[row].push(frames.clone());
                let y = top + row as f32 * step;
                items.push(Placed {
                    item,
                    track,
                    frames,
                    y: y..y + track.row(),
                });
            }
            let start = top;
            top += rows.len() as f32 * step;
            start..top - GAP
        });
        Self { items, tracks }
    }

    pub fn height(&self) -> f32 {
        self.tracks[3].end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_overlaps_lies_in_different_rows() {
        let mut project = Project::new("");
        for start in [0, 50, 100, 60] {
            project.add_text(TextLayer::new("a", start, 100)).unwrap();
        }
        let sound = SoundLayer::new(SoundKind::Voice, "a.wav", 100, 0);
        project.add_sound(sound).unwrap();
        let tracks = Tracks::new(&project);
        let tops: Vec<_> = tracks.items.iter().map(|placed| placed.y.start).collect();
        let first = tops[0];
        assert_eq!(tops[..4], [first, first + 28.0, first, first + 56.0]);
        assert_eq!(tracks.items[4].y, tracks.tracks[3]);
        for pair in tracks.tracks.windows(2) {
            assert_eq!(pair[0].end + GAP, pair[1].start);
        }
        assert_eq!(tracks.height(), tops[4] + 24.0);
    }
}
