use std::sync::Arc;

use sekans_config::ProjectConfig;
use serde::{Deserialize, Serialize};

use crate::SCHEMA_VERSION;

/// A whole video. Clips play one after another without gaps; texts and sounds lie on top.
///
/// The lists change only through the editing methods, which keep the project valid.
/// Read it with [`from_json`](Self::from_json) only: Serde alone does not validate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub(crate) schema_version: u32,
    /// Application version that wrote the project. Reading keeps the stored value.
    pub app_version: String,
    /// Any text, may be empty.
    pub name: String,
    /// Saved, so that ids of deleted items never come back.
    pub(crate) next_id: u64,
    pub(crate) clips: Vec<Clip>,
    pub(crate) texts: Vec<TextLayer>,
    pub(crate) sounds: Vec<SoundLayer>,
}

impl Project {
    /// An empty project.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            app_version: sekans_config::APP_VERSION.to_owned(),
            name: name.into(),
            next_id: 1,
            clips: Vec::new(),
            texts: Vec::new(),
            sounds: Vec::new(),
        }
    }

    /// In the order they play.
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Later texts are drawn over earlier ones.
    pub fn texts(&self) -> &[TextLayer] {
        &self.texts
    }

    pub fn sounds(&self) -> &[SoundLayer] {
        &self.sounds
    }

    pub fn clip(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    pub fn text(&self, id: u64) -> Option<&TextLayer> {
        self.texts.iter().find(|text| text.id == id)
    }

    pub fn sound(&self, id: u64) -> Option<&SoundLayer> {
        self.sounds.iter().find(|sound| sound.id == id)
    }
}

/// A piece of a simulation or video file on the main track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: u64,
    pub source: Source,
    /// Length of the whole source.
    pub source_frames: u32,
    /// First source frame that is shown.
    pub start: u32,
    /// Source frame after the last one.
    pub end: u32,
    /// Percent of the normal speed.
    pub speed: u32,
    pub volume: f32,
    pub muted: bool,
    pub crop: Crop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    /// Shared, because split clips, replays and every undo step hold the same settings.
    #[serde(with = "crate::json::simulation")]
    Simulation(Arc<ProjectConfig>),
    Video {
        path: String,
    },
}

/// Part of the source that fills the 9:16 picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crop {
    /// Share of the width and height of the source. Whoever draws it keeps the picture filled when
    /// the center is close to an edge.
    pub center: Point,
    /// 1 shows as much of the source as fits.
    pub zoom: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            center: Point { x: 0.5, y: 0.5 },
            zoom: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextLayer {
    pub id: u64,
    pub text: String,
    /// First frame on the timeline.
    pub start: u64,
    pub length: u64,
    /// In pixels of the 1080x1920 picture.
    pub center: Point,
    /// Letter size in pixels.
    pub size: f32,
    pub style: TextStyle,
    /// Whether there is a dark, slightly transparent box behind the text.
    pub boxed: bool,
    pub enter: Animation,
    pub exit: Animation,
}

impl TextLayer {
    /// A plain text in the middle of the picture. [`Project::add_text`] gives it its id.
    pub fn new(text: impl Into<String>, start: u64, length: u64) -> Self {
        Self {
            id: 0,
            text: text.into(),
            start,
            length,
            center: Point { x: 540.0, y: 960.0 },
            size: 72.0,
            style: TextStyle::Outlined,
            boxed: false,
            enter: Animation::NONE,
            exit: Animation::NONE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    /// Glowing, like the title of the games.
    Neon,
    /// Bold with a dark outline; readable on everything.
    Outlined,
    /// Nothing but a soft shadow; hard to read on bright pictures without a box.
    Plain,
}

impl TextStyle {
    pub const ALL: [Self; 3] = [Self::Neon, Self::Outlined, Self::Plain];
}

/// How a text appears or disappears. May be longer than the text itself; whoever draws it shortens
/// it then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub kind: AnimationKind,
    /// Means nothing for [`AnimationKind::None`].
    pub frames: u32,
}

impl Animation {
    pub const NONE: Self = Self {
        kind: AnimationKind::None,
        frames: 0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationKind {
    None,
    Fade,
    Slide,
    Pop,
}

impl AnimationKind {
    pub const ALL: [Self; 4] = [Self::None, Self::Fade, Self::Slide, Self::Pop];
}

/// A music or voice file on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundLayer {
    pub id: u64,
    pub kind: SoundKind,
    pub path: String,
    /// Length of the whole file, in video frames.
    pub source_frames: u32,
    /// First frame on the timeline.
    pub start: u64,
    /// First frame of the file that is heard.
    pub source_start: u32,
    /// Frame of the file after the last one.
    pub source_end: u32,
    pub volume: f32,
    /// In frames. Together the fades may be longer than the sound; whoever plays it shortens them
    /// then.
    pub fade_in: u32,
    pub fade_out: u32,
    /// What the voice says. Empty if unknown, always empty for music.
    pub transcript: String,
}

impl SoundLayer {
    /// The whole file. [`Project::add_sound`] gives it its id.
    pub fn new(kind: SoundKind, path: impl Into<String>, source_frames: u32, start: u64) -> Self {
        Self {
            id: 0,
            kind,
            path: path.into(),
            source_frames,
            start,
            source_start: 0,
            source_end: source_frames,
            volume: 1.0,
            fade_in: 0,
            fade_out: 0,
            transcript: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundKind {
    Music,
    Voice,
}

impl SoundKind {
    pub const ALL: [Self; 2] = [Self::Music, Self::Voice];
}
