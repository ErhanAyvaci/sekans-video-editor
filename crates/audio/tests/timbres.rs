//! Measures the finished sound of every timbre.

mod support;

use std::f64::consts::TAU;

use sekans_audio::{Frame, SAMPLE_RATE, Score, pentatonic_hz};
use sekans_config::Timbre;
use support::{db, demo_score, finale, hit, part, play, rms};

const RATE: usize = SAMPLE_RATE as usize;

/// Single notes and the final chord exactly as the user approved them: every 61st frame of each
/// timbre in the order of `Timbre::ALL`, as 16-bit stereo. Made with the code of commit fa59869.
const APPROVED: &[u8] = include_bytes!("data/approved_notes.s16");

#[test]
fn the_approved_notes_have_not_changed() {
    let mut cues = vec![
        hit(0.1, 0, 1.0, -0.5),
        hit(1.1, 5, 0.6, 0.3),
        hit(2.1, 13, 0.35, 0.8),
    ];
    cues.extend(finale(3.0));
    let score = Score {
        cues,
        duration: 6.0,
    };
    let (approved, _) = APPROVED.as_chunks::<2>();
    let mut approved = approved.iter().map(|&bytes| i16::from_le_bytes(bytes));
    for timbre in Timbre::ALL {
        for frame in play(timbre, &score).iter().step_by(61) {
            for sample in frame {
                let sample = (sample * 32767.0).round() as i16;
                // One unit is far below what can be heard; another processor may round that way.
                let difference = sample.abs_diff(approved.next().unwrap());
                assert!(difference <= 1, "{timbre:?}: off by {difference}");
            }
        }
    }
    assert_eq!(approved.next(), None);
}

fn single_note(timbre: Timbre) -> Vec<Frame> {
    let score = Score {
        cues: vec![hit(0.1, 0, 1.0, 0.0)],
        duration: 2.0,
    };
    play(timbre, &score)
}

/// Strength of one frequency in the left channel, seen through a Hann window.
fn tone(sound: &[Frame], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, frame) in sound.iter().enumerate() {
        let window = 0.5 - 0.5 * (TAU * n as f64 / sound.len() as f64).cos();
        let (sin, cos) = (TAU * hz * n as f64 / RATE as f64).sin_cos();
        re += f64::from(frame[0]) * window * cos;
        im += f64::from(frame[0]) * window * sin;
    }
    re.hypot(im) * 4.0 / sound.len() as f64
}

/// Largest value above 14 kHz. The notes hardly reach that high, but any jump does.
fn click_level(sound: &[Frame]) -> f64 {
    const TAPS: i32 = 64;
    const CUTOFF: f64 = 14_000.0 / SAMPLE_RATE as f64;
    let filter: Vec<f64> = (-TAPS..=TAPS)
        .map(|n| {
            let x = f64::from(n);
            let low = if n == 0 {
                2.0 * CUTOFF
            } else {
                (TAU * CUTOFF * x).sin() / (x * TAU / 2.0)
            };
            let window = 0.5 + 0.5 * (x * TAU / 2.0 / f64::from(TAPS + 1)).cos();
            (f64::from(u8::from(n == 0)) - low) * window
        })
        .collect();
    let left: Vec<f64> = sound.iter().map(|frame| frame[0].into()).collect();
    left.windows(filter.len())
        .map(|part| {
            part.iter()
                .zip(&filter)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                .abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn the_demo_is_repeatable_stereo_and_never_clips() {
    let score = demo_score();
    for timbre in Timbre::ALL {
        let sound = play(timbre, &score);
        assert_eq!(sound.len(), (score.duration * RATE as f64) as usize);
        assert_eq!(sound, play(timbre, &score), "{timbre:?}");
        let samples = sound.as_flattened();
        assert!(samples.iter().all(|s| s.abs() <= 0.8), "{timbre:?}");

        let side: Vec<Frame> = sound.iter().map(|f| [f[0] - f[1]; 2]).collect();
        let width = db(rms(&side) / rms(&sound));
        assert!((-20.0..3.0).contains(&width), "{timbre:?}: {width} dB");
        assert!(sound[sound.len() - 1][0].abs() < 1e-4, "{timbre:?}");
    }
}

#[test]
fn many_collisions_do_not_become_a_wall_of_sound() {
    let score = demo_score();
    for timbre in Timbre::ALL {
        let sound = play(timbre, &score);
        // About 4 strikes per second in the middle, more than 30 before the ending.
        let middle = rms(&sound[3 * RATE..5 * RATE]);
        let busy = rms(&sound[8 * RATE..9 * RATE + RATE / 2]);
        let growth = db(busy / middle);
        assert!((-4.0..4.0).contains(&growth), "{timbre:?}: {growth} dB");
    }
}

#[test]
fn there_are_no_clicks_even_when_voices_are_replaced() {
    // 99 strikes per second of the longest timbre replace voices all the time.
    let mut cues: Vec<_> = (0..300)
        .map(|n| hit(f64::from(n) * 0.0101, n % 14, 1.0, 0.0))
        .collect();
    cues.extend(finale(3.1));
    let flood = Score {
        cues,
        duration: 4.0,
    };
    for timbre in Timbre::ALL {
        for score in [&demo_score(), &flood] {
            let mut sound = play(timbre, score);
            let level = db(click_level(&sound));
            println!("{timbre:?}: {level:.1} dBFS");
            assert!(level < -50.0, "{timbre:?}: {level} dBFS");

            // The measurement must notice a cut in the middle of a wave.
            let cut = (RATE..sound.len())
                .find(|&n| sound[n][0].abs() > 0.1)
                .unwrap();
            sound[cut + 1..].fill([0.0; 2]);
            let level = db(click_level(&sound));
            assert!(level > -35.0, "{timbre:?}: missed a click, {level} dBFS");
        }
    }
}

#[test]
fn a_note_is_richer_than_a_sine_and_its_overtones_fade_first() {
    // Overtones as multiples of the note; none of the first ones is an exact harmonic.
    let overtones: [(Timbre, &[f64]); 4] = [
        (Timbre::Marimba, &[3.98, 9.6]),
        (Timbre::Glass, &[2.003, 2.756, 5.404]),
        (Timbre::NeonPluck, &[2.004, 3.012, 4.028, 5.055]),
        (Timbre::Kalimba, &[2.01, 5.92]),
    ];
    for (timbre, ratios) in overtones {
        let sound = single_note(timbre);
        let part = |from, to| part(&sound, from, to);
        // The left copy is tuned slightly low; the windows are too short to resolve that.
        let hz = f64::from(pentatonic_hz(0));
        let (early, late) = (part(0.1, 0.15), part(0.6, 0.65));
        let fundamental = [tone(early, hz), tone(late, hz)];
        let fall = db(fundamental[1] / fundamental[0]);
        println!("{timbre:?}: fundamental {fall:.1} dB in 0.5 s");
        assert!((-45.0..-6.0).contains(&fall), "{timbre:?}: {fall} dB");

        for ratio in ratios {
            let level = [tone(early, hz * ratio), tone(late, hz * ratio)];
            let relative = db(level[0] / fundamental[0]);
            let overtone_fall = db(level[1] / level[0]);
            println!("  x{ratio}: {relative:.1} dB, {overtone_fall:.1} dB in 0.5 s");
            assert!(relative > -40.0, "{timbre:?} x{ratio}: {relative} dB");
            assert!(overtone_fall < fall - 1.0, "{timbre:?} x{ratio}");
        }

        let tail = db(rms(part(1.4, 1.5)) / rms(part(0.1, 0.2)));
        assert!(tail < -25.0, "{timbre:?}: still at {tail} dB after 1.3 s");
    }
}
