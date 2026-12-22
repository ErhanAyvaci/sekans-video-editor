//! Numbers that depend on everything that a game shows. They have to stay the same when code only
//! moves to another place. After a wanted change, copy the new ones from the message of the test.

// Sine and cosine come from the system, so another one may give other numbers.
#![cfg(all(windows, target_arch = "x86_64"))]

mod games;

use games::{change, motions_for, play};
use sekans_config::{BurstCondition, SqueezeEffect};

/// Three seeds for each entry of `motions_for(9.0)`, up to the moment in which the balls could burst.
/// New styles may add theirs, but do not have to.
const GAMES: &[[u64; 3]] = &[
    [
        0x73df_cdce_3482_6174,
        0x5f6b_b76d_add4_006e,
        0x767b_bff1_5a38_ca64,
    ],
    [
        0x25ec_dc11_09a8_0b84,
        0x14be_2555_618f_23e0,
        0xca79_302e_e42a_cdb3,
    ],
    [
        0x4610_9df2_f554_bef4,
        0xe819_bca2_98ea_c1a8,
        0x0c0e_46dd_5ef6_2a50,
    ],
    [
        0xda00_a71f_7eaa_b36f,
        0x7bb0_b856_d8dc_f76a,
        0xf333_ea2c_f207_9596,
    ],
    [
        0xf831_fb5f_9248_4558,
        0x56cc_5038_1162_dec0,
        0x2e08_258f_bbe1_5a7b,
    ],
];

/// The same for whole videos. Seed 3 ends with a burst if it reaches its goal, the others are calm.
const VIDEOS: &[[u64; 3]] = &[
    [
        0x8e91_38c4_3852_2427,
        0x6c06_a70c_83b3_8b34,
        0xc99f_4c67_ceab_6504,
    ],
    [
        0x6ad0_23a2_e173_e718,
        0xb002_6c51_5cbd_2558,
        0x89f8_67f5_4bbd_dca6,
    ],
    [
        0xd5ef_9a0b_a6b1_5546,
        0x861a_aa5d_f28f_58a9,
        0x0c93_ea5c_d449_2498,
    ],
    [
        0x6a94_0862_6481_6748,
        0xf234_cfbc_f5d4_9bbb,
        0x5798_c164_149a_c27d,
    ],
    [
        0x8432_716b_b3cc_f012,
        0x656d_e7f7_e3bc_023d,
        0x1aa5_a353_89d3_fa50,
    ],
];

#[test]
fn every_motion_still_gives_the_same_pictures() {
    let (games, videos): (Vec<_>, Vec<_>) = motions_for(9.0)
        .take(GAMES.len())
        .map(|arms| {
            let records = [1, 2, 3].map(|seed| {
                play(&change(seed, |game| {
                    game.arms = arms.clone();
                    // Everything that matters here is fixed, so that new defaults change nothing.
                    game.ball_radius = 9.0;
                    game.ball_cooldown = 0.25;
                    if game.arms.style().squeezes {
                        game.arms.set("duration", 2.0);
                    }
                    // Both effects take part.
                    game.squeeze_effect = SqueezeEffect::ALL[seed as usize % 2];
                    game.burst_condition = if seed == 3 {
                        BurstCondition::GoalReached
                    } else {
                        BurstCondition::CircleFull
                    };
                    game.goal = 400;
                    game.time_limit = 12.0;
                }))
            });
            assert!(!records[0].bursts && !records[1].bursts);
            (
                records.each_ref().map(|record| record.digest_before_burst),
                records.each_ref().map(|record| record.digest),
            )
        })
        .unzip();
    assert_eq!(games, GAMES, "new: {games:#x?}");
    assert_eq!(videos, VIDEOS, "new: {videos:#x?}");
}
