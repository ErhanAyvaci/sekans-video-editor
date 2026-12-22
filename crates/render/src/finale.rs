//! Shake, flash and vanishing arena of the finale. All of it follows from the time alone, so skipped frames do not
//! matter.

use std::f32::consts::TAU;

use sekans_sim::{FINALE_BURST_AT, Finale};

const SHAKE_SECONDS: f32 = 0.45;
/// Largest offset in pixels.
const SHAKE_PIXELS: f32 = 14.0;

const FLASH_RISE_SECONDS: f32 = 0.05;
const FLASH_FALL_SECONDS: f32 = 0.7;

const ARENA_FADE_SECONDS: f32 = 0.3;

/// Opacity of ring, arms and hub, 0.0..=1.0. They fade once and stay away, so that the balls can
/// scatter freely.
pub(crate) fn arena_opacity(finale: Option<Finale>) -> f32 {
    let Some(time) = since_burst(finale) else {
        return 1.0;
    };
    let left = (1.0 - time / ARENA_FADE_SECONDS).clamp(0.0, 1.0);
    left * left * (3.0 - 2.0 * left)
}

/// Offset of the whole scene in pixels.
pub(crate) fn shake(finale: Option<Finale>) -> [f32; 2] {
    let Some(time) = since_burst(finale).filter(|&time| time < SHAKE_SECONDS) else {
        return [0.0; 2];
    };
    let left = 1.0 - time / SHAKE_SECONDS;
    let reach = SHAKE_PIXELS * left * left;
    [
        reach * (TAU * 11.0 * time + 0.9).sin(),
        reach * (TAU * 14.0 * time + 2.3).sin(),
    ]
}

/// Strength of the flash, 0.0..=1.0. It rises and fades exactly once: repeated flashes are
/// dangerous for viewers with photosensitive epilepsy.
pub(crate) fn flash(finale: Option<Finale>) -> f32 {
    let Some(time) = since_burst(finale) else {
        return 0.0;
    };
    if time < FLASH_RISE_SECONDS {
        time / FLASH_RISE_SECONDS
    } else {
        let left = (1.0 - (time - FLASH_RISE_SECONDS) / FLASH_FALL_SECONDS).max(0.0);
        left * left
    }
}

/// `None` before the burst, and always in a calm finale: then nothing shakes, flashes or vanishes.
fn since_burst(finale: Option<Finale>) -> Option<f32> {
    finale
        .filter(|finale| finale.bursts)
        .map(|finale| finale.elapsed - FINALE_BURST_AT)
        .filter(|&time| time >= 0.0)
}

#[cfg(test)]
mod tests {
    use sekans_sim::{FINALE_DURATION, FRAMES_PER_SECOND, Outcome};

    use super::*;

    fn frames() -> impl Iterator<Item = Option<Finale>> {
        (0..(FINALE_DURATION * FRAMES_PER_SECOND as f32) as u32).map(|frame| {
            Some(Finale {
                outcome: Outcome::GoalReached,
                bursts: true,
                count: 1000,
                elapsed: frame as f32 / FRAMES_PER_SECOND as f32,
            })
        })
    }

    #[test]
    fn there_is_one_flash_that_fades_completely() {
        let strengths: Vec<f32> = frames().map(flash).collect();
        let peak = strengths
            .iter()
            .position(|&strength| strength > 0.95)
            .expect("the flash reaches full strength");
        assert!(strengths[..=peak].is_sorted());
        assert!(strengths[peak..].is_sorted_by(|a, b| a >= b));
        assert_eq!(strengths[..=60], [0.0; 61]);
        assert_eq!(strengths.last(), Some(&0.0));
        assert_eq!(flash(None), 0.0);
    }

    #[test]
    fn the_arena_fades_once_and_stays_away() {
        let opacities: Vec<f32> = frames().map(arena_opacity).collect();
        assert_eq!(opacities[..=60], [1.0; 61]);
        assert!(opacities.is_sorted_by(|a, b| a >= b));
        assert!((0.4..0.6).contains(&opacities[69]), "{}", opacities[69]);
        assert_eq!(opacities[79..], [0.0; 101]);
        assert_eq!(arena_opacity(None), 1.0);
    }

    #[test]
    fn nothing_happens_to_the_picture_in_a_calm_finale() {
        for finale in frames().flatten() {
            let calm = Some(Finale {
                bursts: false,
                ..finale
            });
            assert_eq!(
                (arena_opacity(calm), shake(calm), flash(calm)),
                (1.0, [0.0; 2], 0.0)
            );
        }
    }

    #[test]
    fn the_shake_is_short_and_small() {
        let offsets: Vec<[f32; 2]> = frames().map(shake).collect();
        assert_eq!(offsets[..60], [[0.0; 2]; 60]);
        assert!(offsets[60..80].iter().any(|[x, _]| x.abs() > 4.0));
        assert!(
            offsets
                .iter()
                .flatten()
                .all(|offset| offset.abs() <= SHAKE_PIXELS)
        );
        assert_eq!(offsets[90..], [[0.0; 2]; 90]);
        assert_eq!(shake(None), [0.0; 2]);
    }
}
