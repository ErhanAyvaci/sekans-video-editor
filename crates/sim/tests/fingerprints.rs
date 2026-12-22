//! Numbers that depend on everything that a game shows. They have to stay the same when code only
//! moves to another place. After a wanted change, copy the new ones from the message of the test.

// Sine and cosine come from the system, so another one may give other numbers.
#![cfg(all(windows, target_arch = "x86_64"))]

mod games;

use games::{MOTIONS, change, play, set_motion};
use sekans_config::SqueezeEffect;

/// Three seeds for each entry of `MOTIONS`.
const EXPECTED: [[u64; 3]; 5] = [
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
        0x13ca_8fc5_6a60_e6a6,
        0x48bc_2d39_ff38_9c08,
        0x77f2_003c_0cfa_fc14,
    ],
    [
        0xd68b_f239_0f72_97ac,
        0x27bd_0d6a_f02b_86c3,
        0x6dac_30b7_9270_1a54,
    ],
];

#[test]
fn every_motion_still_gives_the_same_pictures() {
    let found = MOTIONS.map(|motion| {
        [1, 2, 3].map(|seed| {
            let record = play(&change(seed, |game| {
                set_motion(game, motion);
                // Both effects take part.
                game.squeeze_effect = SqueezeEffect::ALL[seed as usize % 2];
                game.goal = 400;
                game.time_limit = 12.0;
            }));
            record.digest
        })
    });
    assert_eq!(found, EXPECTED, "new: {found:#x?}");
}
