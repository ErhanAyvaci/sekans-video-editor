use sekans_config::{ConfigError, GameConfig, ProjectConfig};
use sekans_render::{Effects, FrameReader, FrameRenderer, Gpu, captions};
use sekans_sim::{FINALE_BURST_AT, Simulation, Snapshot, TimedEvent};

use crate::{CancelToken, ExportError, ScreenText};

/// What a run without pictures tells about the video.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rehearsal {
    pub events: Vec<TimedEvent>,
    pub frames: u64,
    /// Length of the video in seconds.
    pub duration: f64,
    pub texts: Vec<ScreenText>,
    /// Seconds at which the encoder has to start afresh.
    pub keyframes: Vec<f64>,
}

/// Seconds from the burst to extra key frames. The first is the end of the flash that
/// `sekans-render` draws, the second comes when most balls have left.
///
/// While the brightness changes, the encoder loses the fine grain of the dark background, and
/// without it the background shows bands and blocks. Only a key frame brings the grain back.
const KEYFRAMES_AFTER_BURST: [f64; 2] = [0.75, 1.4];

/// Plays the game to the end without drawing. Calls `played` with the number of finished frames.
pub(crate) fn rehearse(
    config: &ProjectConfig,
    cancel: &CancelToken,
    mut played: impl FnMut(u64),
) -> Result<Rehearsal, ExportError> {
    let mut simulation = simulation(config)?;
    let mut events = Vec::new();
    while !simulation.is_finished() {
        check(cancel)?;
        simulation.advance_frame(&mut events);
        played(simulation.frame());
    }
    let mut last = Snapshot::default();
    simulation.snapshot(&mut last);
    let duration = simulation.video_time();
    let texts = captions(&config.texts, &last, duration)
        .into_iter()
        .map(|caption| ScreenText {
            text: caption.text,
            start: caption.start,
            end: caption.end,
        })
        .collect();
    let burst = last
        .finale
        .map(|finale| duration - f64::from(finale.elapsed) + f64::from(FINALE_BURST_AT));
    let keyframes = burst.map(|burst| KEYFRAMES_AFTER_BURST.map(|after| burst + after));
    Ok(Rehearsal {
        events,
        frames: simulation.frame(),
        duration,
        texts,
        keyframes: keyframes.map_or(Vec::new(), Vec::from),
    })
}

/// Draws every frame of the video on a graphics device of its own and passes the RGBA pixels to
/// `sink` in order. Returns the number of frames. An error of `sink` stops the drawing.
///
/// [`export_video`](crate::export_video) gets its frames from here. Equal configs give equal
/// frames on the same computer.
///
/// # Panics
///
/// The graphics library may panic if the driver crashes. `export_video` turns that into an error.
pub fn draw_frames(
    config: &ProjectConfig,
    cancel: &CancelToken,
    sink: impl FnMut(&[u8]) -> Result<(), ExportError>,
) -> Result<u64, ExportError> {
    let mut simulation = simulation(config)?;
    draw_on(
        Gpu::headless()?,
        &mut simulation,
        config,
        cancel,
        |_| {},
        sink,
    )
}

/// The sound of a drawn video.
pub(crate) struct DrawnSound {
    pub events: Vec<TimedEvent>,
    /// Length of the video in seconds.
    pub duration: f64,
}

/// [`draw_frames`] that also tells what `rehearse` would, so that the game is played only once.
pub(crate) fn draw_with_sound(
    config: &ProjectConfig,
    cancel: &CancelToken,
    sink: impl FnMut(&[u8]) -> Result<(), ExportError>,
) -> Result<(u64, DrawnSound), ExportError> {
    let mut simulation = simulation(config)?;
    let mut events = Vec::new();
    let gpu = Gpu::headless()?;
    let keep = |new: &[TimedEvent]| events.extend_from_slice(new);
    let frames = draw_on(gpu, &mut simulation, config, cancel, keep, sink)?;
    let duration = simulation.video_time();
    Ok((frames, DrawnSound { events, duration }))
}

fn draw_on(
    gpu: Gpu,
    simulation: &mut Simulation,
    config: &ProjectConfig,
    cancel: &CancelToken,
    mut happened: impl FnMut(&[TimedEvent]),
    mut sink: impl FnMut(&[u8]) -> Result<(), ExportError>,
) -> Result<u64, ExportError> {
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue)?;
    renderer.set_texts(&config.texts);
    let mut reader = FrameReader::new(&renderer);
    let mut effects = Effects::new(config.seed);
    let mut snapshot = Snapshot::default();
    let mut events = Vec::new();
    let mut frames = 0;
    let mut pass_on = |pixels: &[u8]| {
        check(cancel)?;
        frames += 1;
        sink(pixels)
    };

    // The same order as in the preview: the effects get the events of the frame before.
    while !simulation.is_finished() {
        simulation.snapshot(&mut snapshot);
        effects.advance(&snapshot, &events);
        events.clear();
        renderer.render(&snapshot, &effects, config.look);
        if let Some(pixels) = reader.push(&renderer)? {
            pass_on(pixels)?;
        }
        simulation.advance_frame(&mut events);
        happened(&events);
    }
    while let Some(pixels) = reader.pop()? {
        pass_on(pixels)?;
    }
    Ok(frames)
}

/// Name of the game in file names.
pub(crate) fn mode_name(config: &ProjectConfig) -> &'static str {
    match config.mode {
        GameConfig::BallMultiplier(_) => "top-katlama",
    }
}

pub(crate) fn simulation(config: &ProjectConfig) -> Result<Simulation, ExportError> {
    Simulation::from_config(config)
        .map_err(|errors| ExportError::Config(ConfigError::Invalid(errors)))
}

pub(crate) fn check(cancel: &CancelToken) -> Result<(), ExportError> {
    if cancel.is_cancelled() {
        Err(ExportError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use super::*;

    /// Stands in for a driver crash. Whether it ends in an error or a panic is up to wgpu, but it
    /// must end, and the frames so far must not be followed by wrong ones.
    #[test]
    fn a_lost_graphics_device_ends_the_drawing() {
        let gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(error) => {
                let _ = writeln!(std::io::stderr(), "ATLANDI: ekran kartı yok: {error}");
                return;
            }
        };
        let config = ProjectConfig::default();
        let device = gpu.device.clone();
        let mut simulation = simulation(&config).unwrap();
        let mut frames = 0;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let sink = |_: &[u8]| {
                frames += 1;
                if frames == 10 {
                    device.destroy();
                }
                Ok(())
            };
            let cancel = CancelToken::new();
            draw_on(gpu, &mut simulation, &config, &cancel, |_| {}, sink)
        }));
        match &result {
            Ok(drawn) => assert!(matches!(drawn, Err(ExportError::Render(_))), "{drawn:?}"),
            Err(_) => println!("wgpu panicked"),
        }
        assert!((10..14).contains(&frames), "{frames}");
    }
}
