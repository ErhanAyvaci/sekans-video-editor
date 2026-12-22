//! Numbers that depend on everything that a game shows. They have to stay the same when code only
//! moves to another place. After a wanted change, copy the new ones from the message of the test.

// Sine and cosine come from the system, so another one may give other numbers.
#![cfg(all(windows, target_arch = "x86_64"))]

mod games;

use games::{change, motions, play};
use sekans_config::SqueezeEffect;

/// Three seeds for each entry of `motions`. New styles may add theirs, but do not have to.
const EXPECTED: &[[u64; 3]] = &[
    [
        0xa1d0_b441_ee0b_e314,
        0xd249_72f5_ff07_578e,
        0x9ec8_b61d_166e_68cd,
    ],
    [
        0x9461_f17a_77f4_f290,
        0x936f_0ad8_6a55_ae0e,
        0x305e_6be2_5219_e505,
    ],
    [
        0x52a9_1a77_de07_a936,
        0xffd9_7a37_2727_6739,
        0x1224_5095_7b24_ea01,
    ],
    [
        0x9025_949a_1f55_041e,
        0xca7a_e399_2f55_5f5c,
        0x06a9_fdb5_addc_2215,
    ],
    [
        0xd68b_f239_0f72_97ac,
        0x27bd_0d6a_f02b_86c3,
        0x6dac_30b7_9270_1a54,
    ],
];

#[test]
fn every_motion_still_gives_the_same_pictures() {
    let found: Vec<[u64; 3]> = motions()
        .take(EXPECTED.len())
        .map(|arms| {
            [1, 2, 3].map(|seed| {
                let record = play(&change(seed, |game| {
                    game.arms = arms.clone();
                    // Both effects take part.
                    game.squeeze_effect = SqueezeEffect::ALL[seed as usize % 2];
                    game.goal = 400;
                    game.time_limit = 12.0;
                }));
                record.digest
            })
        })
        .collect();
    assert_eq!(found, EXPECTED, "new: {found:#x?}");
}
