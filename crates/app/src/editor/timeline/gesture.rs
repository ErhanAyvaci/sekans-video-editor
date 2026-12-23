//! What dragging an item with the mouse does to it.

use sekans_project::{Clip, Item, Project, SoundLayer, TextLayer};

use crate::editor::desk::Desk;

/// Part of an item that is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    Middle,
    Start,
    End,
}

/// The item before it was dragged.
enum Before {
    Clip { clip: Clip, start: u64 },
    Text(TextLayer),
    Sound(SoundLayer),
}

pub struct Gesture {
    before: Before,
    grip: Grip,
    /// Frame of the timeline where the mouse went down.
    held: f64,
    /// Frame of the timeline where the mouse is.
    pub pointer: f64,
    /// Where the item was caught by something else.
    pub caught: Option<u64>,
}

impl Gesture {
    pub fn new(project: &Project, item: Item, grip: Grip, held: f64) -> Option<Self> {
        let before = match item {
            Item::Project => return None,
            Item::Clip(id) => {
                let (start, clip) = project.clip_starts().find(|(_, clip)| clip.id == id)?;
                Before::Clip {
                    clip: clip.clone(),
                    start,
                }
            }
            Item::Text(id) => Before::Text(project.text(id)?.clone()),
            Item::Sound(id) => Before::Sound(project.sound(id)?.clone()),
        };
        Some(Self {
            before,
            grip,
            held,
            pointer: held,
            caught: None,
        })
    }

    pub fn item(&self) -> Item {
        match &self.before {
            Before::Clip { clip, .. } => Item::Clip(clip.id),
            Before::Text(text) => Item::Text(text.id),
            Before::Sound(sound) => Item::Sound(sound.id),
        }
    }

    /// Whether a clip is on its way to another place in the row. It stays where it is until the
    /// mouse is released.
    pub fn is_moving_clip(&self) -> bool {
        matches!(self.before, Before::Clip { .. }) && self.grip == Grip::Middle
    }

    /// Frames by which the mouse was moved.
    pub fn distance(&self) -> f64 {
        self.pointer - self.held
    }

    /// How far the clips have to be drawn to the right of their place. When the start of a clip is
    /// dragged, its end stays under the eyes until the mouse is released.
    pub fn shift(&self, project: &Project) -> i64 {
        match (&self.before, self.grip) {
            (Before::Clip { clip, .. }, Grip::Start) => project
                .clip(clip.id)
                .map_or(0, |now| clip.length() as i64 - now.length() as i64),
            _ => 0,
        }
    }

    /// The mouse was moved. Edges that come closer than `reach` frames to something are caught.
    pub fn follow(&mut self, desk: &mut Desk, pointer: f64, reach: f64) {
        self.pointer = pointer;
        if self.is_moving_clip() {
            return;
        }
        let distance = self.distance().round() as i64;
        let project = desk.project();
        let (start, length) = match &self.before {
            Before::Clip { clip, start } => (*start as i64, clip.length() as i64),
            Before::Text(text) => (text.start as i64, text.length as i64),
            Before::Sound(sound) => {
                let frames = sound.frames();
                (sound.start as i64, (frames.end - frames.start) as i64)
            }
        };
        let end = start + length;
        let edges: &[i64] = match self.grip {
            Grip::Middle => &[start, end],
            Grip::Start => &[start],
            Grip::End => &[end],
        };
        let targets = targets(project, self.item(), desk.playback.frame());
        let (more, caught) = catch(edges, distance, &targets, reach);
        self.caught = caught;
        let distance = distance + more;

        let (item, grip) = (self.item(), self.grip);
        let key = format!("{item:?} {grip:?}");
        match &self.before {
            Before::Clip { clip, .. } => {
                let (start, end) = trimmed(clip, grip, distance);
                desk.drag(&key, |project| project.trim_clip(clip.id, start, end));
            }
            Before::Text(text) => {
                let mut text = text.clone();
                match grip {
                    Grip::Middle => text.start = (start + distance).max(0) as u64,
                    Grip::Start => {
                        text.start = (start + distance).clamp(0, end - 1) as u64;
                        text.length = end as u64 - text.start;
                    }
                    Grip::End => text.length = (length + distance).max(1) as u64,
                }
                desk.drag(&key, |project| project.replace_text(text));
            }
            Before::Sound(sound) => {
                let mut sound = sound.clone();
                let (first, last) = (i64::from(sound.source_start), i64::from(sound.source_end));
                match grip {
                    Grip::Middle => sound.start = (start + distance).max(0) as u64,
                    Grip::Start => {
                        // Neither before the file nor before the video.
                        let distance = distance.clamp(-first.min(start), length - 1);
                        sound.start = (start + distance) as u64;
                        sound.source_start = (first + distance) as u32;
                    }
                    Grip::End => {
                        let most = i64::from(sound.source_frames);
                        sound.source_end = (last + distance).clamp(first + 1, most) as u32;
                    }
                }
                desk.drag(&key, |project| project.replace_sound(sound));
            }
        }
    }

    /// The mouse was released.
    pub fn finish(self, desk: &mut Desk) {
        if self.is_moving_clip()
            && let Item::Clip(id) = self.item()
        {
            let place = drop_place(desk.project(), self.pointer);
            let from = desk.project().clips().iter().position(|c| c.id == id);
            if let Some(from) = from {
                let to = if place > from { place - 1 } else { place };
                desk.edit(|project| project.move_clip(id, to));
            }
        }
        desk.end_drag();
    }

    /// Puts everything back.
    pub fn cancel(self, desk: &mut Desk) {
        let project = desk.project();
        let is_changed = match &self.before {
            Before::Clip { clip, .. } => project.clip(clip.id) != Some(clip),
            Before::Text(text) => project.text(text.id) != Some(text),
            Before::Sound(sound) => project.sound(sound.id) != Some(sound),
        };
        if is_changed {
            desk.undo();
        }
        desk.end_drag();
    }
}

/// Number of clips in front of the place where a clip would be dropped.
pub fn drop_place(project: &Project, pointer: f64) -> usize {
    let middle = |(start, clip): &(u64, &Clip)| *start as f64 + clip.length() as f64 / 2.0;
    project
        .clip_starts()
        .take_while(|clip| middle(clip) < pointer)
        .count()
}

/// First and last source frame of a clip whose edge was moved.
fn trimmed(clip: &Clip, grip: Grip, distance: i64) -> (u32, u32) {
    let source = |length: i64| length.max(1) * i64::from(clip.speed) / 100;
    let length = clip.length() as i64;
    let (start, end) = (i64::from(clip.start), i64::from(clip.end));
    // The length is rounded, so an edge that was not moved must not be computed.
    match grip {
        _ if distance == 0 => (clip.start, clip.end),
        Grip::Start => {
            let start = end - source(length - distance).max(1);
            (start.max(0) as u32, clip.end)
        }
        Grip::End => {
            let end = start + source(length + distance).max(1);
            (clip.start, end.min(clip.source_frames.into()) as u32)
        }
        Grip::Middle => (clip.start, clip.end),
    }
}

/// Everything that catches an edge of `item`.
fn targets(project: &Project, item: Item, playhead: u64) -> Vec<u64> {
    let mut targets = vec![0, playhead];
    // The clips behind move together with the edge of a clip.
    if !matches!(item, Item::Clip(_)) {
        targets.extend(project.clip_starts().map(|(start, _)| start));
        targets.push(project.duration());
    }
    let texts = project.texts().iter();
    let texts = texts.filter(|text| item != Item::Text(text.id));
    let sounds = project.sounds().iter();
    let sounds = sounds.filter(|sound| item != Item::Sound(sound.id));
    let layers = texts
        .map(TextLayer::frames)
        .chain(sounds.map(SoundLayer::frames));
    targets.extend(layers.flat_map(|frames| [frames.start, frames.end]));
    targets
}

/// How much further one of the edges has to go to reach the nearest target, and that target.
fn catch(edges: &[i64], distance: i64, targets: &[u64], reach: f64) -> (i64, Option<u64>) {
    edges
        .iter()
        .flat_map(|edge| {
            let edge = edge + distance;
            targets
                .iter()
                .map(move |target| (*target as i64 - edge, *target))
        })
        .filter(|(rest, _)| rest.abs() as f64 <= reach)
        .min_by_key(|(rest, _)| rest.abs())
        .map_or((0, None), |(rest, target)| (rest, Some(target)))
}

#[cfg(test)]
mod tests {
    use sekans_project::{SoundKind, Source};

    use super::*;

    /// Two clips of 300 and 200 frames, a text from 400 to 450 and a sound from 100 to 160.
    fn desk() -> Desk {
        let mut project = Project::new("");
        for frames in [300, 200] {
            let path = "a.mp4".to_owned();
            let end = project.clips().len();
            project
                .add_clip(end, Source::Video { path }, frames)
                .unwrap();
        }
        project.add_text(TextLayer::new("a", 400, 50)).unwrap();
        let mut sound = SoundLayer::new(SoundKind::Music, "a.mp3", 600, 100);
        (sound.source_start, sound.source_end) = (60, 120);
        project.add_sound(sound).unwrap();
        Desk::new(project)
    }

    /// Without anything that catches.
    fn drag(desk: &mut Desk, item: Item, grip: Grip, distance: f64) -> Gesture {
        let mut gesture = Gesture::new(desk.project(), item, grip, 1000.0).unwrap();
        gesture.follow(desk, 1000.0 + distance / 2.0, 0.0);
        gesture.follow(desk, 1000.0 + distance, 0.0);
        gesture
    }

    #[test]
    fn clips_are_trimmed_within_their_source() {
        let mut desk = desk();
        for (speed, grip, distance, range) in [
            (100, Grip::End, -100.0, (0, 200)),
            (100, Grip::End, 50.0, (0, 300)),
            (100, Grip::End, -900.0, (0, 1)),
            (100, Grip::Start, 100.0, (100, 300)),
            (100, Grip::Start, -100.0, (0, 300)),
            (100, Grip::Start, 900.0, (299, 300)),
            (50, Grip::End, -100.0, (0, 250)),
            (50, Grip::Start, 100.0, (50, 300)),
            (200, Grip::End, -50.0, (0, 200)),
            (30, Grip::End, 0.0, (0, 300)),
        ] {
            desk.edit(|project| project.set_clip_speed(1, speed));
            desk.end_drag();
            let gesture = drag(&mut desk, Item::Clip(1), grip, distance);
            let clip = desk.project().clip(1).unwrap();
            assert_eq!((clip.start, clip.end), range, "{speed} {grip:?} {distance}");
            // The end of the clip stays in its place while the start is dragged.
            let shift = gesture.shift(desk.project());
            let is_start = grip == Grip::Start && distance > 0.0;
            assert_eq!(shift > 0, is_start, "{speed} {grip:?} {distance}");
            gesture.cancel(&mut desk);
            let clip = desk.project().clip(1).unwrap();
            assert_eq!((clip.start, clip.end), (0, 300));
        }
    }

    #[test]
    fn texts_and_sounds_are_moved_and_trimmed() {
        for (grip, distance, frames) in [
            (Grip::Middle, 30.0, 430..480),
            (Grip::Middle, -900.0, 0..50),
            (Grip::Start, 30.0, 430..450),
            (Grip::Start, 900.0, 449..450),
            (Grip::End, 100.0, 400..550),
            (Grip::End, -900.0, 400..401),
        ] {
            let mut desk = desk();
            drag(&mut desk, Item::Text(3), grip, distance).finish(&mut desk);
            assert_eq!(desk.project().text(3).unwrap().frames(), frames);
            desk.undo();
            assert!(!desk.can_undo(), "one step");
        }
        for (grip, distance, start, source) in [
            (Grip::Middle, -30.0, 70, 60..120),
            (Grip::Start, -90.0, 40, 0..120),
            (Grip::Start, 900.0, 159, 119..120),
            (Grip::End, 900.0, 100, 60..600),
            (Grip::End, -900.0, 100, 60..61),
        ] {
            let mut desk = desk();
            drag(&mut desk, Item::Sound(4), grip, distance).finish(&mut desk);
            let sound = desk.project().sound(4).unwrap();
            assert_eq!(sound.start, start, "{grip:?} {distance}");
            assert_eq!(sound.source_start..sound.source_end, source);
        }
    }

    #[test]
    fn edges_are_caught_nearby() {
        let mut desk = desk();
        let mut gesture = Gesture::new(desk.project(), Item::Text(3), Grip::Middle, 410.0).unwrap();
        // The end comes to the end of the video.
        gesture.follow(&mut desk, 456.0, 6.0);
        assert_eq!(desk.project().text(3).unwrap().frames(), 450..500);
        assert_eq!(gesture.caught, Some(500));
        gesture.follow(&mut desk, 440.0, 6.0);
        assert_eq!(desk.project().text(3).unwrap().frames(), 430..480);
        assert_eq!(gesture.caught, None);
        // The start comes to the second clip.
        gesture.follow(&mut desk, 313.0, 6.0);
        assert_eq!(desk.project().text(3).unwrap().frames(), 300..350);
    }

    #[test]
    fn a_clip_is_dropped_between_others() {
        for (pointer, order) in [
            (100.0, [1, 2]),
            (380.0, [1, 2]),
            (420.0, [2, 1]),
            (9999.0, [2, 1]),
        ] {
            let mut desk = desk();
            let mut gesture =
                Gesture::new(desk.project(), Item::Clip(1), Grip::Middle, 50.0).unwrap();
            gesture.follow(&mut desk, pointer, 6.0);
            assert!(!desk.can_undo(), "nothing happens before it is dropped");
            gesture.finish(&mut desk);
            let ids: Vec<_> = desk.project().clips().iter().map(|clip| clip.id).collect();
            assert_eq!(ids, order, "{pointer}");
        }
    }
}
