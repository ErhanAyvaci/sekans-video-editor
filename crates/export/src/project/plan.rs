//! What a project shows and plays, in the terms of the compositor and the mixer. The preview and
//! the exported video both follow this, so that they cannot differ.

use sekans_project::{AnimationKind, Clip, Project, SoundLayer, TextStyle};
use sekans_render as render;

use crate::media::SAMPLES_PER_FRAME;

/// The texts to draw over a frame of the timeline, in drawing order.
pub fn texts_at(project: &Project, frame: u64) -> Vec<render::Text<'_>> {
    let texts = project.texts_at(frame);
    texts
        .map(|(layer, frame)| render::Text {
            text: &layer.text,
            center: [layer.center.x, layer.center.y],
            size: layer.size,
            style: match layer.style {
                TextStyle::Neon => render::TextStyle::Neon,
                TextStyle::Outlined => render::TextStyle::Outlined,
                TextStyle::Plain => render::TextStyle::Plain,
            },
            boxed: layer.boxed,
            enter: animation(layer.enter),
            exit: animation(layer.exit),
            frame: to_u32(frame),
            length: to_u32(layer.length),
        })
        .collect()
}

fn animation(animation: sekans_project::Animation) -> render::Animation {
    render::Animation {
        kind: match animation.kind {
            AnimationKind::None => render::AnimationKind::None,
            AnimationKind::Fade => render::AnimationKind::Fade,
            AnimationKind::Slide => render::AnimationKind::Slide,
            AnimationKind::Pop => render::AnimationKind::Pop,
        },
        frames: animation.frames,
    }
}

fn to_u32(frames: u64) -> u32 {
    u32::try_from(frames).unwrap_or(u32::MAX)
}

/// Where a sound comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SoundOrigin<'a> {
    Clip(&'a Clip),
    Layer(&'a SoundLayer),
}

/// One track of the mixer. `start`, `length` and the fades are samples on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedSound<'a> {
    pub origin: SoundOrigin<'a>,
    pub start: u64,
    pub length: u64,
    pub volume: f32,
    pub fade_in: u64,
    pub fade_out: u64,
    /// Index of the track whose sound goes on in this one without a gap.
    pub continues: Option<usize>,
    /// First frame of the source.
    pub from: u32,
    /// Percent.
    pub speed: u32,
}

/// All sounds of a project: first one for every clip, in their order, then the layers. A muted clip
/// is there as well, with the volume 0.
pub fn sounds(project: &Project) -> Vec<PlannedSound<'_>> {
    let mut sounds: Vec<PlannedSound<'_>> = Vec::new();
    let mut before: Option<&Clip> = None;
    for (index, (start, clip)) in project.clip_starts().enumerate() {
        // At another speed every part is stretched on its own, so they do not fit exactly.
        let goes_on = before.is_some_and(|before| {
            (before.speed, clip.speed) == (100, 100)
                && before.end == clip.start
                && before.source == clip.source
        });
        sounds.push(PlannedSound {
            origin: SoundOrigin::Clip(clip),
            start: samples(start),
            length: samples(clip.length()),
            volume: if clip.muted { 0.0 } else { clip.volume },
            fade_in: 0,
            fade_out: 0,
            continues: goes_on.then(|| index - 1),
            from: clip.start,
            speed: clip.speed,
        });
        before = Some(clip);
    }
    sounds.extend(project.sound_spans().map(|span| PlannedSound {
        origin: SoundOrigin::Layer(span.sound),
        start: samples(span.frames.start),
        length: samples(span.frames.end - span.frames.start),
        volume: span.sound.volume,
        fade_in: samples(span.sound.fade_in.into()),
        fade_out: samples(span.sound.fade_out.into()),
        continues: None,
        from: span.source.start,
        speed: 100,
    }));
    sounds
}

fn samples(frames: u64) -> u64 {
    frames * SAMPLES_PER_FRAME as u64
}

#[cfg(test)]
mod tests {
    use sekans_project::{SoundKind, Source, TextLayer};

    use super::*;

    fn project() -> Project {
        let mut project = Project::new("");
        let path = "a.mp4".to_owned();
        project.add_clip(0, Source::Video { path }, 100).unwrap();
        project
    }

    #[test]
    fn a_split_clip_goes_on_until_one_part_changes() {
        let mut project = project();
        let second = project.split_clip(40).unwrap();
        let plan = sounds(&project);
        assert_eq!((plan[0].start, plan[0].length), (0, 40 * 800));
        assert_eq!((plan[1].start, plan[1].length), (40 * 800, 60 * 800));
        assert_eq!((plan[1].from, plan[1].continues), (40, Some(0)));

        project.set_clip_muted(second, true).unwrap();
        assert_eq!(sounds(&project)[1].volume, 0.0);
        project.set_clip_speed(second, 50).unwrap();
        let plan = sounds(&project);
        assert_eq!((plan[1].length, plan[1].continues), (120 * 800, None));
    }

    #[test]
    fn layers_end_with_the_video() {
        let mut project = project();
        let mut music = SoundLayer::new(SoundKind::Music, "b.mp3", 500, 30);
        (music.source_start, music.fade_out) = (7, 20);
        project.add_sound(music).unwrap();
        let plan = sounds(&project);
        assert_eq!((plan[1].start, plan[1].length), (30 * 800, 70 * 800));
        assert_eq!((plan[1].from, plan[1].fade_out), (7, 20 * 800));

        let mut text = TextLayer::new("Merhaba", 10, 50);
        text.boxed = true;
        project.add_text(text).unwrap();
        assert!(texts_at(&project, 9).is_empty());
        let texts = texts_at(&project, 12);
        assert_eq!(
            (texts[0].text, texts[0].frame, texts[0].length),
            ("Merhaba", 2, 50)
        );
        assert!(texts[0].boxed);
    }
}
