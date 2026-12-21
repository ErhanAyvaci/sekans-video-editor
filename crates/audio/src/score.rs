use crate::{Frame, Synth, Timbre, samples};

/// Hits closer together than this many seconds sound as one.
pub const MERGE_WINDOW: f64 = 0.010;

/// One collision to be heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Seconds of video time.
    pub time: f64,
    /// Step of the pentatonic scale, see [`pentatonic_hz`](crate::pentatonic_hz).
    pub step: u32,
    /// Strength, 0.0..=1.0.
    pub velocity: f32,
    /// -1.0 is left, 1.0 is right.
    pub pan: f32,
}

/// Everything that is heard in one video.
#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    pub hits: Vec<Hit>,
    /// Second at which the ending is played.
    pub finale: Option<f64>,
    /// Length of the result in seconds.
    pub duration: f64,
}

/// Sorts hits by time and joins those within [`MERGE_WINDOW`] of the first of their group.
///
/// The joined hit has the time of the first, the note and side of the strongest, and a
/// strength that grows with the energy of all.
pub fn merge_hits(hits: &[Hit]) -> Vec<Hit> {
    let mut sorted = hits.to_vec();
    sorted.sort_by(|a, b| a.time.total_cmp(&b.time));

    let mut merged = Vec::new();
    let mut rest = sorted.as_slice();
    while let Some(&first) = rest.first() {
        let size = rest.partition_point(|hit| hit.time - first.time < MERGE_WINDOW);
        let (group, later) = rest.split_at(size.max(1));
        let strongest = group.iter().fold(first, |best, &hit| {
            if hit.velocity > best.velocity {
                hit
            } else {
                best
            }
        });
        let energy: f32 = group.iter().map(|hit| hit.velocity.powi(2)).sum();
        merged.push(Hit {
            time: first.time,
            velocity: energy.sqrt().min(1.0),
            ..strongest
        });
        rest = later;
    }
    merged
}

/// Renders a whole score. The end is faded out, so it can be cut there without a click.
pub fn mix(timbre: Timbre, score: &Score) -> Vec<Frame> {
    const FADE_SECONDS: f64 = 0.4;
    let length = samples(score.duration);
    let fade_start = length.saturating_sub(samples(FADE_SECONDS));
    let finale = score.finale.map(samples);
    let hits = merge_hits(&score.hits);
    let mut hits = hits.iter().peekable();

    let mut synth = Synth::new(timbre);
    let mut out = Vec::with_capacity(length);
    for n in 0..length + Synth::LATENCY {
        while let Some(hit) = hits.next_if(|hit| samples(hit.time) <= n) {
            synth.strike(hit.step, hit.velocity, hit.pan);
        }
        if finale == Some(n) {
            synth.finale();
        }
        if n == fade_start {
            synth.fade_out((length - fade_start) as f64 / f64::from(crate::SAMPLE_RATE));
        }
        let frame = synth.next_frame();
        if n >= Synth::LATENCY {
            out.push(frame);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(time: f64, step: u32, velocity: f32) -> Hit {
        Hit {
            time,
            step,
            velocity,
            pan: 0.0,
        }
    }

    #[test]
    fn hits_within_10_ms_become_one() {
        let hits = [
            hit(1.009, 7, 0.4),
            hit(1.0, 3, 0.3),
            hit(1.0101, 9, 0.5),
            hit(2.0, 1, 1.0),
        ];
        let merged = merge_hits(&hits);
        assert_eq!(merged.len(), 3);
        assert_eq!((merged[0].time, merged[0].step), (1.0, 7));
        assert!((merged[0].velocity - 0.5).abs() < 1e-6);
        assert_eq!(merged[1], hits[2]);
        assert_eq!(merged[2], hits[3]);
    }

    #[test]
    fn a_long_chain_of_close_hits_is_not_swallowed() {
        // 4 ms apart: the window restarts with every group, so each holds three hits.
        let hits: Vec<Hit> = (0..99).map(|n| hit(f64::from(n) * 0.004, 0, 0.1)).collect();
        assert_eq!(merge_hits(&hits).len(), 33);
    }

    #[test]
    fn merged_strength_is_limited() {
        let hits = [hit(0.0, 0, 1.0); 20];
        assert_eq!(merge_hits(&hits), [hit(0.0, 0, 1.0)]);
        assert!(merge_hits(&[]).is_empty());
    }

    #[test]
    fn a_hit_is_heard_at_its_time() {
        let score = Score {
            hits: vec![hit(0.5, 0, 1.0)],
            finale: None,
            duration: 1.5,
        };
        let sound = mix(Timbre::Marimba, &score);
        assert_eq!(sound.len(), 72_000);
        let start = sound.iter().position(|f| f[0].abs() > 1e-3).unwrap();
        // Within half a video frame at 60 FPS.
        assert!((24_000..24_400).contains(&start), "{start}");
        assert!(sound[71_999][0].abs() < 1e-4);
    }
}
