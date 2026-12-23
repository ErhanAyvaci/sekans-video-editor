//! What an audio thread relies on.
#![allow(unsafe_code, reason = "counting allocations needs a global allocator")]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sekans_audio::{Cue, Frame, Memory, Mixer, Player, SAMPLE_RATE, Sound, Track};
use sekans_config::{SoundConfig, Timbre};
use support::{finale, flood, hit, sound};

const RATE: usize = SAMPLE_RATE as usize;

/// Counts what the current thread allocates, frees or resizes.
struct Counting;

thread_local! {
    static CALLS: Cell<u32> = const { Cell::new(0) };
}

fn count() {
    CALLS.with(|calls| calls.set(calls.get() + 1));
}

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(memory, layout) }
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(memory, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn playing_never_allocates() {
    let before_new = CALLS.get();
    let mut player = Player::new(&sound(Timbre::NeonPluck));
    assert!(CALLS.get() > before_new, "the counter must work");

    let mut score = flood();
    // The dense end with the finale and the burst, moved to the start.
    score.cues.retain(|cue| cue.time >= 42.0);
    let before = CALLS.get();
    let mut loudest = 0.0_f32;
    // One second too early at once, so that the queue fills up.
    let mut cues = score.cues.iter().peekable();
    for n in 0..6 * RATE {
        let ahead = n as f64 / RATE as f64 + 43.0;
        while let Some(cue) = cues.next_if(|cue| cue.time <= ahead) {
            player.push_cue(Cue {
                time: cue.time - 42.0,
                ..*cue
            });
        }
        if n == RATE {
            player.set_sound(&sound(Timbre::Glass));
        }
        loudest = loudest.max(player.next_frame()[0].abs());
    }
    assert_eq!(CALLS.get() - before, 0);
    assert!(loudest > 0.1);
}

#[test]
fn the_mixer_never_allocates_while_playing() {
    let tracks = (0..20).map(|n| Track {
        start: n * 2000,
        length: 60_000,
        volume: 1.0,
        fade_in: n * 500,
        fade_out: 0,
        continues: None,
        samples: Memory {
            sound: vec![[0.3, -0.3]; RATE].into(),
            offset: 0,
        },
    });
    let mut mixer = Mixer::new(tracks.collect(), 2 * RATE as u64);
    let mut out = [[0.0; 2]; 480];
    let before = CALLS.get();
    let mut peak = 0.0_f32;
    for n in 0..1000 {
        if n % 150 == 0 {
            mixer.seek(n * 90);
        }
        mixer.set_volume(n as usize % 25, n as f32 / 1000.0);
        mixer.fill(&mut out);
        peak = peak.max(out[0][0]);
    }
    assert_eq!(CALLS.get() - before, 0);
    assert!(peak > 0.5);
}

fn seconds(player: &mut Player, seconds: usize) -> Vec<Frame> {
    (0..seconds * RATE).map(|_| player.next_frame()).collect()
}

fn loudest(sound: &[Frame]) -> f32 {
    sound.as_flattened().iter().fold(0.0, |loudest, sample| {
        assert!(sample.is_finite());
        loudest.max(sample.abs())
    })
}

#[test]
fn broken_numbers_do_no_harm() {
    let mut player = Player::new(&sound(Timbre::Marimba));
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        player.push_cue(hit(0.0, 3, bad, 0.0));
        player.push_cue(hit(0.1, 3, 0.5, bad));
        player.push_cue(hit(0.2, u32::MAX, 1e30, 1e30));
        player.push_cue(hit(f64::from(bad), 3, 0.5, 0.0));
        player.set_sound(&SoundConfig {
            timbre: Timbre::Marimba,
            volume: bad,
            ..SoundConfig::default()
        });
        loudest(&seconds(&mut player, 1));
    }
    // The echo has survived: silence, then a normal note.
    player.set_sound(&sound(Timbre::Marimba));
    let rest = seconds(&mut player, 4);
    assert!(loudest(&rest[3 * RATE..]) < 1e-4);
    player.push_cue(hit(player.position(), 0, 1.0, 0.0));
    assert!(loudest(&seconds(&mut player, 1)) > 0.1);
}

#[test]
fn an_ending_is_heard_even_if_it_is_late_or_has_no_valid_time() {
    for time in [f64::NAN, f64::INFINITY, -3.0, 1e12, 0.5] {
        let mut player = Player::new(&sound(Timbre::Glass));
        seconds(&mut player, 2);
        for cue in finale(time) {
            player.push_cue(cue);
        }
        assert!(loudest(&seconds(&mut player, 1)) > 0.1, "{time}");
        // It ends by itself.
        assert_eq!(
            loudest(&seconds(&mut player, 3)[2 * RATE + RATE / 2..]),
            0.0
        );
    }
}

#[test]
fn a_stalled_preview_catches_up_without_a_blast() {
    let mut player = Player::new(&sound(Timbre::Kalimba));
    seconds(&mut player, 2);
    // Two seconds of events arrive at once.
    for n in 0..200 {
        player.push_cue(hit(f64::from(n) * 0.01, 5, 1.0, 0.0));
    }
    assert!(loudest(&seconds(&mut player, 1)) <= 0.8);
}

#[test]
fn a_volume_change_has_no_step() {
    let mut player = Player::new(&sound(Timbre::Kalimba));
    player.push_cue(hit(0.0, 0, 1.0, 0.0));
    let before = seconds(&mut player, 1);
    let largest_step = |sound: &[Frame]| {
        let steps = sound.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
        steps.fold(0.0, f32::max)
    };
    player.set_sound(&SoundConfig {
        timbre: Timbre::Kalimba,
        volume: 0.0,
        ..SoundConfig::default()
    });
    let after = seconds(&mut player, 1);
    assert!(largest_step(&after) <= largest_step(&before));
    assert_eq!(loudest(&after[RATE / 2..]), 0.0);
    player.push_cue(Cue {
        time: player.position(),
        sound: Sound::Finale,
    });
    assert_eq!(loudest(&seconds(&mut player, 1)), 0.0);
}
