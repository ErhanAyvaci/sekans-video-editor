//! The separate levels for hits, milestones and the finale.

mod support;

use sekans_audio::{Cue, Frame, MAX_VOICES, Player, SAMPLE_RATE, Score, Sound, mix};
use sekans_config::{SoundConfig, Timbre};
use sekans_sim::StepRate;
use support::{Rehearsal, click_level, db, finale, flood, hit, part, play, rms, sound};

const RATE: usize = SAMPLE_RATE as usize;

/// Hits, milestones, finale.
fn levels(timbre: Timbre, [hit, milestone, finale]: [f32; 3]) -> SoundConfig {
    SoundConfig {
        hit_volume: hit,
        milestone_volume: milestone,
        finale_volume: finale,
        ..sound(timbre)
    }
}

/// A reached goal, and a round that runs out of time. Both have hits and milestones.
fn rounds() -> [Score; 2] {
    [(300, 45.0), (1000, 9.0)].map(|(goal, limit)| {
        let (events, duration) = Rehearsal::new(StepRate::Hz240, goal, limit).run();
        Score::from_events(&events, duration)
    })
}

fn for_every_timbre(check: impl Fn(Timbre) + Sync) {
    std::thread::scope(|scope| {
        for timbre in Timbre::ALL {
            let check = &check;
            scope.spawn(move || check(timbre));
        }
    });
}

/// FNV-1a over the exact bits of every sample.
fn digest(sound: &[Frame]) -> u64 {
    let bytes = sound.as_flattened().iter().flat_map(|s| s.to_le_bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Both [`rounds`] in every timbre, made with the code of commit eb53b28, before there were
/// separate levels. Optimized code rounds differently, so it has its own digests. Another
/// compiler or processor may do so too: then make them anew with that commit.
const BEFORE_LEVELS: [[u64; 2]; 4] = if cfg!(debug_assertions) {
    [
        [0x91c3_5e7b_862f_799a, 0x32f4_6591_1569_ceb0],
        [0x60b5_fe37_07cf_0edd, 0x1bb2_eb99_8595_301b],
        [0x884b_7555_b8cd_32c7, 0x6a81_d424_c973_aeda],
        [0x0210_0c9a_5f03_c685, 0xc0bc_5622_f3b7_8433],
    ]
} else {
    [
        [0x8bb8_36bb_881b_5f76, 0x3d15_a40b_2e26_26df],
        [0xb77f_f9f5_4912_913c, 0x1bb2_eb99_8595_301b],
        [0x7092_26a0_b490_dc32, 0x8686_69ce_d0d1_2e2e],
        [0x3842_4319_4c2c_c9a7, 0x67ce_eea3_aa97_eccc],
    ]
};

#[test]
fn full_levels_sound_exactly_as_before() {
    let rounds = rounds();
    for_every_timbre(|timbre| {
        let index = Timbre::ALL.iter().position(|&t| t == timbre).unwrap();
        let digests = rounds.each_ref().map(|round| digest(&play(timbre, round)));
        assert_eq!(digests, BEFORE_LEVELS[index], "{timbre:?}");
    });
}

#[test]
fn every_level_silences_only_its_own_sounds() {
    let score = |sounds: &[Sound]| Score {
        cues: sounds
            .iter()
            .map(|&s| Cue {
                time: 0.1,
                sound: s,
            })
            .collect(),
        duration: 1.5,
    };
    let sounds = [
        vec![score(&[hit(0.0, 3, 1.0, 0.0).sound])],
        vec![score(&[Sound::Milestone { step: 4 }])],
        vec![
            score(&[Sound::Goal, Sound::Finale]),
            score(&[Sound::Finale]),
            score(&[Sound::Goal, Sound::Burst]),
            score(&[Sound::Burst]),
        ],
    ];
    for (group, scores) in sounds.iter().enumerate() {
        for score in scores {
            let mut muted = [1.0; 3];
            muted[group] = 0.0;
            let mut alone = [0.0; 3];
            alone[group] = 1.0;
            let play = |volumes| mix(&levels(Timbre::NeonPluck, volumes), score).unwrap();
            assert!(play(muted).iter().all(|frame| *frame == [0.0; 2]));
            assert!(rms(&play(alone)) > 0.01);
            assert_eq!(play(alone), play([1.0; 3]));
        }
    }
}

/// If a level changed anything about the other sounds (which notes play, when, or which ones make
/// room for others), the parts would not add up. They are quiet here so that the limiter, which
/// all sounds share, has nothing to do.
#[test]
fn the_groups_add_up_to_the_whole() {
    const QUIET: f32 = 0.2;
    let [reached, _] = rounds();
    for_every_timbre(|timbre| {
        let play = |volumes| mix(&levels(timbre, volumes), &reached).unwrap();
        let whole = play([QUIET; 3]);
        let parts = [0, 1, 2].map(|group| {
            let mut volumes = [0.0; 3];
            volumes[group] = QUIET;
            play(volumes)
        });
        assert!(parts.iter().all(|part| rms(part) > 1e-3), "{timbre:?}");
        for (n, frame) in whole.iter().enumerate() {
            for side in 0..2 {
                let sum: f32 = parts.iter().map(|part| part[n][side]).sum();
                assert!((sum - frame[side]).abs() < 1e-5, "{timbre:?} at {n}");
            }
        }
    });
}

#[test]
fn muted_notes_keep_their_places() {
    // The dense end with a milestone, the finale and the burst, moved to the start.
    let mut score = flood();
    score.cues.retain(|cue| cue.time >= 44.0);
    let mut players = [[1.0; 3], [0.0, 1.0, 1.0], [1.0, 0.0, 0.0]]
        .map(|volumes| Player::new(&levels(Timbre::Glass, volumes)));
    let mut cues = score.cues.iter().peekable();
    let mut most = 0;
    for n in 0..3 * RATE {
        let now = n as f64 / RATE as f64 + 44.0;
        while let Some(cue) = cues.next_if(|cue| cue.time <= now) {
            let time = cue.time - 44.0;
            for player in &mut players {
                player.push_cue(Cue { time, ..*cue });
            }
        }
        for player in &mut players {
            player.next_frame();
        }
        let voices = players.each_ref().map(Player::active_voices);
        assert_eq!(voices, [voices[0]; 3]);
        most = most.max(voices[0]);
    }
    assert_eq!(most, MAX_VOICES);
}

#[test]
fn no_mix_of_levels_clips() {
    let mut score = flood();
    score.cues.retain(|cue| cue.time >= 40.0);
    for cue in &mut score.cues {
        cue.time -= 40.0;
    }
    score.duration -= 40.0;
    for_every_timbre(|timbre| {
        for volumes in [[1.0, 0.0, 0.0], [0.0, 1.0, 1.0], [0.3, 1.0, 0.6]] {
            let sound = mix(&levels(timbre, volumes), &score).unwrap();
            let samples = sound.as_flattened();
            assert!(samples.iter().all(|s| s.abs() <= 0.8), "{timbre:?}");
        }
    });
}

/// Each group rings while its level goes down to zero and up again.
#[test]
fn a_level_changes_sounding_notes_without_a_click() {
    let cues = [
        vec![hit(0.0, 0, 1.0, 0.0)],
        vec![Cue {
            time: 0.0,
            sound: Sound::Milestone { step: 0 },
        }],
        finale(0.0).to_vec(),
    ];
    for_every_timbre(|timbre| {
        for (group, cues) in cues.iter().enumerate() {
            // Full, then the given volumes, then full again.
            let play = |between: [f32; 3]| {
                let mut player = Player::new(&sound(timbre));
                cues.iter().for_each(|&cue| player.push_cue(cue));
                let mut played: Vec<Frame> = Vec::new();
                for (volumes, seconds) in [([1.0; 3], 0.3), (between, 0.3), ([1.0; 3], 0.4)] {
                    player.set_sound(&levels(timbre, volumes));
                    let count = (seconds * RATE as f64) as usize;
                    played.extend((0..count).map(|_| player.next_frame()));
                }
                played
            };
            let mut muted = [1.0; 3];
            muted[group] = 0.0;
            let (played, unchanged) = (play(muted), play([1.0; 3]));
            let change = |from, to| {
                let [now, normal] = [&played, &unchanged].map(|s| rms(part(s, from, to)));
                db(now / normal)
            };
            // Only the echo is left, then the note itself is back.
            let (during, after) = (change(0.5, 0.6), change(0.75, 0.85));
            println!("{timbre:?} {group}: {during:.1} dB, then {after:.1} dB");
            assert!(during < -10.0, "{timbre:?} {group}: {during} dB");
            assert!(after.abs() < 2.0, "{timbre:?} {group}: {after} dB");
            let level = db(click_level(&played));
            println!("{timbre:?} {group}: {level:.1} dBFS");
            assert!(level < -50.0, "{timbre:?} {group}: {level} dBFS");
        }
    });
}

#[test]
fn broken_levels_are_silent_and_do_no_harm() {
    for bad in [f32::NAN, f32::INFINITY, -1.0] {
        let mut player = Player::new(&levels(Timbre::Kalimba, [bad; 3]));
        player.push_cue(hit(0.0, 0, 1.0, 0.0));
        assert!((0..RATE).all(|_| player.next_frame() == [0.0; 2]));
        player.set_sound(&sound(Timbre::Kalimba));
        player.push_cue(hit(player.position(), 0, 1.0, 0.0));
        let after: Vec<Frame> = (0..RATE).map(|_| player.next_frame()).collect();
        assert!(rms(&after) > 0.01);
    }
}
