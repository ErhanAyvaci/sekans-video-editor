use std::sync::Arc;

use sekans_config::ProjectConfig;
use sekans_project::{Clip, Project, Source};
use sekans_render::{
    Compositor, Effects, FRAME_HEIGHT, FRAME_WIDTH, FrameReader, FrameRenderer, Gpu, Image, Picture,
};
use sekans_sim::{Simulation, Snapshot, TimedEvent};

use super::export::Files;
use super::plan::texts_at;
use crate::draw::{check, simulation};
use crate::media::{FrameSource, MediaFile};
use crate::{CancelToken, ExportError, FfmpegTools};

/// Draws every frame of a project and passes the RGBA pixels to `sink` in order. Returns the
/// number of frames.
pub(super) fn draw_project(
    tools: &FfmpegTools,
    project: &Project,
    files: &Files,
    cancel: &CancelToken,
    mut sink: impl FnMut(&[u8]) -> Result<(), ExportError>,
) -> Result<u64, ExportError> {
    let gpu = Gpu::headless()?;
    let limit = gpu.device.limits().max_texture_dimension_2d;
    let mut compositor = Compositor::new(gpu.device.clone(), gpu.queue.clone())?;
    let mut reader = FrameReader::new(&compositor);
    let mut frames = 0;
    let mut pass_on = |pixels: &[u8]| {
        check(cancel)?;
        frames += 1;
        sink(pixels)
    };

    // Kept after its clip: the next one often shows the same game a little later.
    let mut game: Option<Game> = None;
    for (start, clip) in project.clip_starts() {
        let mut compose = |frame: u64, image: Image| {
            let picture = Picture {
                image,
                center: [clip.crop.center.x, clip.crop.center.y],
                zoom: clip.crop.zoom,
            };
            compositor.render(Some(picture), &texts_at(project, start + frame))?;
            if let Some(pixels) = reader.push(&compositor)? {
                pass_on(pixels)?;
            }
            Ok::<_, ExportError>(())
        };
        match &clip.source {
            Source::Simulation(config) => {
                let game = Game::open(&mut game, &gpu, config, clip.start)?;
                for frame in 0..clip.length() {
                    let image = game.draw(clip.source_frame(frame), cancel)?;
                    compose(frame, Image::Frame(image))?;
                }
            }
            Source::Video { path } => {
                let mut video = Video::open(tools, &files[path.as_str()], clip, limit, cancel)?;
                for frame in 0..clip.length() {
                    let image = video.show(clip.source_frame(frame))?;
                    compose(frame, image)?;
                }
            }
        }
    }
    while let Some(pixels) = reader.pop()? {
        pass_on(pixels)?;
    }
    Ok(frames)
}

/// A game that is drawn from time to time while it goes on.
struct Game {
    config: Arc<ProjectConfig>,
    renderer: FrameRenderer,
    simulation: Simulation,
    effects: Effects,
    /// State in the current frame.
    snapshot: Snapshot,
    events: Vec<TimedEvent>,
    /// Frame in the texture of the renderer.
    drawn: Option<u64>,
}

impl Game {
    /// Makes `game` ready for frame `from` of a config. Goes on with it if it is not past that yet.
    fn open<'g>(
        game: &'g mut Option<Self>,
        gpu: &Gpu,
        config: &Arc<ProjectConfig>,
        from: u32,
    ) -> Result<&'g mut Self, ExportError> {
        let old = game.take();
        let goes_on = old
            .as_ref()
            .is_some_and(|old| old.config == *config && old.simulation.frame() <= u64::from(from));
        let next = match old {
            Some(old) if goes_on => old,
            old => {
                let mut renderer = match old {
                    Some(old) => old.renderer,
                    None => FrameRenderer::new(gpu.device.clone(), gpu.queue.clone())?,
                };
                renderer.set_texts(&config.texts);
                let simulation = simulation(config)?;
                let mut effects = Effects::new(config.seed);
                let mut snapshot = Snapshot::default();
                simulation.snapshot(&mut snapshot);
                effects.advance(&snapshot, &[]);
                Self {
                    config: Arc::clone(config),
                    renderer,
                    simulation,
                    effects,
                    snapshot,
                    events: Vec::new(),
                    drawn: None,
                }
            }
        };
        Ok(game.insert(next))
    }

    /// Draws a frame that is not before the last one. The effects see every frame on the way.
    fn draw(&mut self, frame: u32, cancel: &CancelToken) -> Result<&FrameRenderer, ExportError> {
        let frame = u64::from(frame);
        while self.simulation.frame() < frame && !self.simulation.is_finished() {
            check(cancel)?;
            self.simulation.advance_frame(&mut self.events);
            self.simulation.snapshot(&mut self.snapshot);
            self.effects.advance(&self.snapshot, &self.events);
            self.events.clear();
        }
        if self.drawn != Some(frame) {
            self.renderer
                .render(&self.snapshot, &self.effects, self.config.look);
            self.drawn = Some(frame);
        }
        Ok(&self.renderer)
    }
}

/// The pictures of a video clip.
struct Video {
    source: FrameSource,
    /// Frame that comes next out of `source`.
    next: u32,
    pixels: Vec<u8>,
}

impl Video {
    fn open(
        tools: &FfmpegTools,
        media: &MediaFile,
        clip: &Clip,
        limit: u32,
        cancel: &CancelToken,
    ) -> Result<Self, ExportError> {
        let last = clip.source_frame(clip.length() - 1);
        let frames = u64::from(clip.start)..u64::from(last) + 1;
        let size = media
            .video
            .as_ref()
            .map(|video| (video.width, video.height));
        let cover = cover(size.unwrap_or_default(), clip.crop.zoom, limit);
        Ok(Self {
            source: FrameSource::open(tools, media, frames, cover, cancel)?,
            next: clip.start,
            pixels: Vec::new(),
        })
    }

    /// Reads up to a frame that is not before the last one.
    fn show(&mut self, frame: u32) -> Result<Image<'_>, ExportError> {
        while self.next <= frame {
            // There are always enough: the length has been checked, and a file that has changed
            // since then or cannot be read gives an error.
            self.source.read(&mut self.pixels)?;
            self.next += 1;
        }
        let (width, height) = self.source.size();
        Ok(Image::Rgba {
            pixels: &self.pixels,
            width,
            height,
        })
    }
}

/// The size to read a video of `size` in: every pixel of the frame gets one of its own, also when
/// only a part of the picture is shown. Very long pictures are kept within the `limit` of textures.
fn cover(size: (u32, u32), zoom: f32, limit: u32) -> (u32, u32) {
    let [width, height] = [FRAME_WIDTH, FRAME_HEIGHT].map(|side| (side as f32 * zoom).ceil());
    let scale = (width / size.0 as f32).max(height / size.1 as f32).min(1.0);
    let longest = size.0.max(size.1);
    if longest as f32 * scale <= limit as f32 {
        return (width as u32, height as u32);
    }
    // One side decides, the other is far larger than 1.
    let short = u64::from(limit) * u64::from(size.0.min(size.1)) / u64::from(longest);
    let short = short as u32;
    if size.0 > size.1 {
        (1, short)
    } else {
        (short, 1)
    }
}

#[cfg(test)]
mod tests {
    use std::hash::{DefaultHasher, Hasher};
    use std::io::Write;

    use super::*;
    use crate::draw_frames;
    use crate::project::sound::tests::config;

    fn hash(rgba: &[u8]) -> u64 {
        let mut hasher = DefaultHasher::new();
        hasher.write(rgba);
        hasher.finish()
    }

    /// Every frame of a game as `export_video` draws it.
    fn game(config: &ProjectConfig) -> Vec<u64> {
        let mut frames = Vec::new();
        draw_frames(config, &CancelToken::new(), |rgba| {
            frames.push(hash(rgba));
            Ok(())
        })
        .unwrap();
        frames
    }

    #[test]
    fn a_game_looks_the_same_in_every_clip() {
        let tools = match (FfmpegTools::from_path(), Gpu::headless()) {
            (Ok(tools), Ok(_)) => tools,
            _ => {
                let _ = writeln!(std::io::stderr(), "ATLANDI: FFmpeg veya ekran kartı yok");
                return;
            }
        };
        let first = Arc::new(config());
        let second = Arc::new(ProjectConfig {
            seed: 6,
            ..config()
        });
        let games = [&first, &second].map(|config| (Arc::clone(config), game(config)));

        let mut project = Project::new("");
        // Game, first and last frame, speed.
        let end = games[0].1.len() as u32;
        for (index, (which, from, to, speed)) in [
            (0, 0, end, 100),
            // Starts over in the middle, then goes on after a gap.
            (0, 50, 120, 200),
            (0, 140, 160, 50),
            (1, 100, 130, 100),
            (0, end - 60, end, 150),
        ]
        .into_iter()
        .enumerate()
        {
            let (config, frames) = &games[which];
            let source = Source::Simulation(Arc::clone(config));
            let id = index as u64 + 1;
            let length = frames.len() as u32;
            project.add_clip(index, source, length).unwrap();
            project.trim_clip(id, from, to).unwrap();
            project.set_clip_speed(id, speed).unwrap();
        }
        let expected: Vec<u64> = (0..project.duration())
            .map(|frame| {
                let shown = project.clip_at(frame).unwrap();
                let is_first = shown.clip.source == Source::Simulation(Arc::clone(&first));
                games[usize::from(!is_first)].1[shown.source_frame as usize]
            })
            .collect();

        let mut drawn = Vec::new();
        let cancel = CancelToken::new();
        let count = draw_project(&tools, &project, &Files::new(), &cancel, |rgba| {
            drawn.push(hash(rgba));
            Ok(())
        });
        assert_eq!(count.unwrap(), project.duration());
        assert_eq!(drawn.len(), expected.len());
        let different: Vec<_> = (0..drawn.len())
            .filter(|&frame| drawn[frame] != expected[frame])
            .collect();
        assert!(different.is_empty(), "{different:?}");
    }

    #[test]
    fn a_zoomed_picture_is_read_larger() {
        assert_eq!(cover((3840, 2160), 1.0, 8192), (1080, 1920));
        assert_eq!(cover((3840, 2160), 2.0, 8192), (2160, 3840));
        assert_eq!(cover((3840, 2160), 1.37, 8192), (1480, 2631));
        // Wider than a texture can be.
        assert_eq!(cover((16_384, 2000), 4.0, 8192), (1, 1000));
        assert_eq!(cover((2000, 16_384), 4.0, 8192), (1000, 1));
    }
}
