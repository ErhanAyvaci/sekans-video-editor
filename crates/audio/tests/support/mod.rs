//! The demo scenario shared by the tests and the `timbre_samples` example.

use sekans_audio::{Hit, MAX_STEP, Score};

/// Twelve seconds of a typical round: few collisions at first, dozens per second at the end.
///
/// The number of balls doubles with the collisions, and the notes rise with it.
pub fn demo_score() -> Score {
    const FINALE: f64 = 9.6;
    const FIRST_RATE: f64 = 1.3;
    const LAST_RATE: f64 = 45.0;
    let mut state = 20_261_221_u64;
    let mut random = move || {
        // Numerical Recipes LCG; the high bits are random enough here.
        state = state.wrapping_mul(6_364_136_223_846_793_005);
        state = state.wrapping_add(1_442_695_040_888_963_407);
        (state >> 40) as f64 / (1u64 << 24) as f64
    };

    let mut hits = Vec::new();
    let mut time = 0.4;
    while time < FINALE - 0.15 {
        let progress = time / FINALE;
        let base = progress * f64::from(MAX_STEP - 4);
        let velocity = 0.35 + 0.65 * random().powi(2);
        hits.push(Hit {
            time,
            step: (base + random() * 5.0) as u32,
            velocity: velocity as f32,
            pan: (random() * 2.0 - 1.0) as f32,
        });
        let rate = FIRST_RATE * (LAST_RATE / FIRST_RATE).powf(progress);
        time += (0.4 + 1.2 * random()) / rate;
    }
    Score {
        hits,
        finale: Some(FINALE),
        duration: 12.5,
    }
}
