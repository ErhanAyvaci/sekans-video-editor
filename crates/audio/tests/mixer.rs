//! The mixer of the editor.

mod support;

use std::f32::consts::{FRAC_1_SQRT_2, TAU};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;

use sekans_audio::{Frame, Memory, Mixer, SAMPLE_RATE, Samples, Track, mix_down, write_wav};
use support::{click_level, db, random_numbers};

const RATE: usize = SAMPLE_RATE as usize;
const VIDEO_FRAME: u64 = 800;

fn tone(hz: f32, level: f32, length: usize) -> Arc<[Frame]> {
    // A cosine starts at its crest, the worst place for a cut.
    let sample = |n: usize| level * (TAU * hz * (n as f32 / RATE as f32)).cos();
    (0..length).map(|n| [sample(n), -sample(n)]).collect()
}

fn track(start: u64, length: u64, sound: &Arc<[Frame]>, offset: u64) -> Track<Memory> {
    Track {
        start,
        length,
        volume: 1.0,
        fade_in: 0,
        fade_out: 0,
        continues: None,
        samples: Memory {
            sound: sound.clone(),
            offset,
        },
    }
}

fn render<S: Samples>(tracks: Vec<Track<S>>, length: usize) -> Vec<Frame> {
    let mut out = vec![[9.0; 2]; length];
    Mixer::new(tracks, length as u64).fill(&mut out);
    out
}

fn peak(sound: &[Frame]) -> f32 {
    sound.as_flattened().iter().fold(0.0, |peak, sample| {
        assert!(sample.is_finite());
        peak.max(sample.abs())
    })
}

/// A path for one test, without an old file.
fn file(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sekans-mixer-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn a_click_lies_exactly_on_its_sample() {
    let mut sound = vec![[0.0; 2]; 9000];
    sound[5000] = [0.5, -0.25];
    let sound: Arc<[Frame]> = sound.into();
    let start = 100 * VIDEO_FRAME;
    // 1000 samples of the source are cut off.
    let mixer = || Mixer::new(vec![track(start, 8000, &sound, 1000)], 120 * VIDEO_FRAME);
    let expected = start as usize + 4000;
    for block in [1, 7, 256, 480, 1024, 100_000] {
        let mut mixer = mixer();
        let mut out = vec![[9.0; 2]; mixer.length() as usize + 500];
        for part in out.chunks_mut(block) {
            mixer.fill(part);
        }
        for (n, frame) in out.iter().enumerate() {
            let wanted = if n == expected {
                [0.5, -0.25]
            } else {
                [0.0; 2]
            };
            assert_eq!(*frame, wanted, "sample {n}, block {block}");
        }
        assert_eq!(mixer.position(), mixer.length());
    }
}

#[test]
fn a_split_clip_sounds_like_one() {
    let sound = tone(220.0, 0.5, 3 * RATE);
    let whole = render(vec![track(800, 80_000, &sound, 300)], 100_000);
    let halves = |continues| {
        let first = track(800, 40_000, &sound, 300);
        let second = Track {
            continues,
            ..track(40_800, 40_000, &sound, 40_300)
        };
        vec![first, second]
    };
    assert!(render(halves(Some(0)), 100_000) == whole);

    // Without the mark there is a short gap, but no click.
    let apart = render(halves(None), 100_000);
    assert!(peak(&apart[40_795..40_805]) < 0.03);
    let click = db(click_level(&apart[38_000..43_000]) / 0.5);
    assert!(click < -60.0, "{click} dB");

    // Marks that make no sense are ignored.
    for wrong in [1, 7, usize::MAX] {
        assert!(render(halves(Some(wrong)), 100_000) == apart);
    }
    let mut faded = halves(Some(0));
    faded[0].fade_out = 4000;
    assert!(peak(&render(faded, 100_000)[40_795..40_805]) < 0.03);
    // The rest of the clip lies behind the end of the timeline, so the first half ends it.
    let ended = render(halves(Some(0)), 40_800);
    assert!(peak(&ended[40_795..]) < 0.03);
}

#[test]
fn a_seam_between_different_volumes_glides() {
    let sound = tone(220.0, 0.5, 3 * RATE);
    let quiet = Track {
        volume: 0.2,
        continues: Some(0),
        ..track(40_000, 40_000, &sound, 40_000)
    };
    let out = render(vec![track(0, 40_000, &sound, 0), quiet], 80_000);
    let click = db(click_level(&out[38_000..43_000]) / 0.5);
    assert!(click < -60.0, "{click} dB");
    // No gap, and the new volume soon after.
    assert!(peak(&out[39_890..40_110]) > 0.4);
    assert!((peak(&out[41_000..42_000]) - 0.1).abs() < 1e-3);
}

#[test]
fn the_edges_of_a_part_do_not_click() {
    let sound = tone(100.0, 0.5, RATE);
    let out = render(vec![track(4000, 20_000, &sound, 0)], 30_000);
    let mut hard = vec![[0.0; 2]; 30_000];
    hard[4000..24_000].copy_from_slice(&sound[..20_000]);
    let (soft, hard) = (db(click_level(&out)), db(click_level(&hard)));
    println!("click: {soft:.1} dBFS, hard cut {hard:.1} dBFS");
    assert!(soft < hard - 35.0 && soft < -55.0, "{soft} dB, {hard} dB");
    // Only the edges change.
    assert_eq!(out[4192..23_808], sound[192..19_808]);
}

#[test]
fn fades_have_equal_power() {
    let ones: Arc<[Frame]> = vec![[0.5; 2]; 40_000].into();
    let first = Track {
        fade_out: 10_000,
        ..track(0, 20_000, &ones, 0)
    };
    let second = Track {
        fade_in: 10_000,
        ..track(10_000, 20_000, &ones, 0)
    };
    let down = render(vec![first], 30_000);
    let up = render(vec![second], 30_000);
    let power = |n: usize| (down[n][0] / 0.5).powi(2) + (up[n][0] / 0.5).powi(2);
    for n in 10_000..20_000 {
        assert!((power(n) - 1.0).abs() < 1e-4, "{n}");
        assert!(up[n][0] >= up[n - 1][0] && down[n][0] <= down[n - 1][0]);
    }
    assert!((up[15_000][0] / 0.5 - FRAC_1_SQRT_2).abs() < 1e-3);
}

#[test]
fn fades_longer_than_the_part_shrink_in_proportion() {
    let ones: Arc<[Frame]> = vec![[0.5; 2]; 40_000].into();
    let faded = |fade_in, fade_out| Track {
        fade_in,
        fade_out,
        ..track(0, 8000, &ones, 0)
    };
    let short = render(vec![faded(2000, 6000)], 8000);
    let long = render(vec![faded(20_000, 60_000)], 8000);
    assert!(short == long);
    assert!((long[2000][0] - 0.5).abs() < 1e-3);
    for (fade_in, fade_out) in [(u64::MAX, u64::MAX), (u64::MAX, 0), (0, u64::MAX)] {
        let out = render(vec![faded(fade_in, fade_out)], 8000);
        assert!(peak(&out) > 0.45);
        assert!(peak(&out[..1]) < 0.01 && peak(&out[7999..]) < 0.01);
    }
}

#[test]
fn many_loud_parts_stay_below_the_limit() {
    let tracks: Vec<_> = (0..20)
        .map(|n| track(n * 4000, 90_000, &tone(100.0 + n as f32, 1.0, 90_000), 0))
        .collect();
    let out = render(tracks, 200_000);
    let peak = peak(&out);
    assert!(peak > 0.7 && peak <= 0.8001, "{peak}");
    let click = db(click_level(&out));
    assert!(click < -50.0, "{click} dB");
}

/// Overlapping parts with fades and a seam.
fn scene(level: f32) -> Vec<Track<Memory>> {
    let low = tone(110.0, level, 5 * RATE);
    let high = tone(660.0, level, 5 * RATE);
    let seam = Track {
        volume: 0.4,
        continues: Some(0),
        ..track(60_000, 60_000, &low, 60_000)
    };
    let faded = Track {
        fade_in: 30_000,
        fade_out: 20_000,
        ..track(20_000, 120_000, &high, 7)
    };
    vec![track(0, 60_000, &low, 0), seam, faded]
}

#[test]
fn seeking_gives_what_playing_there_gives() {
    const LENGTH: usize = 150_000;
    let mut random = random_numbers(5);
    for (level, tolerance) in [(0.3, 0.0), (1.0, 0.002)] {
        let played = render(scene(level), LENGTH);
        let mut mixer = Mixer::new(scene(level), LENGTH as u64);
        let mut places = vec![0, 59_999, 60_000, 60_100, LENGTH - 1, LENGTH];
        places.extend((0..30).map(|_| (random() * LENGTH as f64) as usize));
        for place in places {
            mixer.seek(place as u64);
            assert_eq!(mixer.position(), place as u64);
            let mut out = vec![[9.0; 2]; (LENGTH - place).min(60_000)];
            mixer.fill(&mut out);
            // A loud place needs a second until the limiter has forgotten what came before.
            let settled = if tolerance == 0.0 { 0 } else { RATE };
            for (n, (a, b)) in out.iter().zip(&played[place..]).enumerate().skip(settled) {
                let error = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
                assert!(error <= tolerance, "{place} + {n}: {error}");
            }
        }
        mixer.seek(u64::MAX);
        assert_eq!(mixer.position(), LENGTH as u64);
    }
}

#[test]
fn a_volume_change_while_playing_does_not_click() {
    let sound = tone(220.0, 0.5, 3 * RATE);
    let mut mixer = Mixer::new(vec![track(0, 100_000, &sound, 0)], 100_000);
    let mut out = vec![[0.0; 2]; 80_000];
    let volumes = [1.0, 0.0, 1.0, 0.3, f32::NAN, 1.0, -4.0, 0.7];
    for (part, volume) in out.chunks_mut(10_000).zip(volumes) {
        // The second call comes while the first is still on its way.
        mixer.set_volume(0, 0.5);
        mixer.fill(&mut part[..100]);
        mixer.set_volume(0, volume);
        mixer.fill(&mut part[100..]);
    }
    mixer.set_volume(3, 1.0);
    let click = db(click_level(&out[1000..]) / 0.5);
    assert!(click < -60.0, "{click} dB");
    for (part, volume) in out.chunks(10_000).zip(volumes) {
        let volume = volume.max(0.0);
        assert!((peak(&part[5000..]) - 0.5 * volume).abs() < 1e-3);
    }
}

#[test]
fn broken_input_is_silent_and_does_no_harm() {
    let good = tone(220.0, 0.5, RATE);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let broken: Arc<[Frame]> = vec![[bad, 0.25]; RATE].into();
        let out = render(vec![track(0, RATE as u64, &broken, 0)], RATE);
        assert!(out.iter().all(|frame| frame[0] == 0.0));
        assert_eq!(out[RATE / 2][1], 0.25);
        let silent = Track {
            volume: bad,
            ..track(0, RATE as u64, &good, 0)
        };
        assert_eq!(peak(&render(vec![silent], RATE)), 0.0);
    }
    let huge: Arc<[Frame]> = vec![[f32::MAX, f32::MIN]; RATE].into();
    let loud = || Track {
        volume: f32::MAX,
        ..track(0, RATE as u64, &huge, 0)
    };
    assert!(peak(&render(vec![loud(), loud()], RATE)) <= 0.8001);

    let end = u64::MAX;
    for (start, length, offset) in [
        (end, end, 0),
        (0, end, end),
        (5, 0, 0),
        (end, 1, 0),
        (1, end, 0),
    ] {
        peak(&render(vec![track(start, length, &good, offset)], RATE));
        let mut endless = Mixer::new(vec![track(start, length, &good, offset)], end);
        endless.seek(end);
        endless.fill(&mut [[0.0; 2]; 1000]);
    }
    assert_eq!(peak(&render(Vec::<Track<Memory>>::new(), 1000)), 0.0);
    render(vec![track(0, 100, &good, 0)], 0);
}

#[test]
fn a_source_that_ends_early_leaves_silence() {
    let short = tone(220.0, 0.5, 10_000);
    let out = render(vec![track(1000, 30_000, &short, 4000)], 40_000);
    assert!(peak(&out[6000..7000]) > 0.4);
    assert_eq!(peak(&out[7000..]), 0.0);
}

/// Makes its sound while playing, and checks the order in which it is asked for.
struct Stream {
    next: u64,
}

impl Samples for Stream {
    fn read(&mut self, start: u64, out: &mut [Frame]) {
        assert!(start == self.next || start == 0);
        assert!(out.len() <= 256 && out.iter().all(|frame| *frame == [0.0; 2]));
        self.next = start + out.len() as u64;
        for (frame, n) in out.iter_mut().zip(start..) {
            *frame = [0.4 * (n as f32 * 0.02).sin(); 2];
        }
    }
}

#[test]
fn mixing_down_writes_what_is_played() {
    let sources: [Box<dyn Samples>; 2] = [
        Box::new(Stream { next: 0 }),
        Box::new(Memory {
            sound: tone(500.0, 0.3, 90_000),
            offset: 0,
        }),
    ];
    let tracks = sources
        .into_iter()
        .zip([0, 12_345])
        .map(|(samples, start)| {
            let Track {
                volume,
                fade_in,
                fade_out,
                continues,
                ..
            } = track(0, 0, &tone(1.0, 0.0, 0), 0);
            Track {
                start,
                length: 100_000,
                volume,
                fade_in,
                fade_out,
                continues,
                samples,
            }
        });
    let mut mixer = Mixer::new(tracks.collect(), 123_457);
    let mut played = vec![[0.0; 2]; 123_457];
    mixer.fill(&mut played);
    let (path, expected) = (file("whole.wav"), file("expected.wav"));
    write_wav(&expected, &played).unwrap();

    let mut steps = Vec::new();
    let result = mix_down(&mut mixer, &path, |written| {
        steps.push(written);
        ControlFlow::Continue(())
    });
    assert_eq!(result.unwrap(), ControlFlow::Continue(()));
    assert_eq!(steps, [48_000, 96_000, 123_457]);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 44 + 123_457 * 4);
    assert!(bytes == std::fs::read(&expected).unwrap());

    let result = mix_down(&mut mixer, &path, |_| ControlFlow::Break(()));
    assert_eq!(result.unwrap(), ControlFlow::Break(()));
    assert!(!path.exists(), "a cancelled file must not stay");
    std::fs::remove_file(expected).unwrap();
}

#[test]
fn a_timeline_that_does_not_fit_into_a_file_is_an_error() {
    let path = file("long.wav");
    let mut mixer = Mixer::new(Vec::<Track<Memory>>::new(), 1 << 31);
    let error = mix_down(&mut mixer, &path, |_| ControlFlow::Continue(())).unwrap_err();
    assert!(error.to_string().contains("çok uzun"));
    assert!(!path.exists());
}
