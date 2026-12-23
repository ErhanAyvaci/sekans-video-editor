//! How far the sound of a clip with a changed speed is from its picture.
//!
//! Every event is a flash and a beep that start together and last 0.1 s. Measured is the time from
//! the first frame of the result that shows the flash to the start of the beep. The pictures are
//! only calculated, which makes hundreds of events a matter of seconds; `project.rs` looks at
//! real videos.
//!
//! `SEKANS_SAMPLE_FOLDER` keeps the table of the long measurement.

#[path = "support/clips.rs"]
mod clips;
#[path = "support/folder.rs"]
mod folder;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::thread;

use sekans_audio::Frame;
use sekans_export::media::{MediaFile, SAMPLES_PER_FRAME, SoundSource, inspect};
use sekans_export::{CancelToken, FfmpegTools};
use sekans_project::{Clip, Crop, Source};

/// Length of the file in frames.
const FRAMES: u32 = 660;
/// Length of an event in frames.
const EVENT: u32 = 6;
/// The beeps have a level of 0.5. They count as started at a fifth of it: above what AAC and the
/// blending of `atempo` leave in the silence before, and below the first peak of every beep. Half
/// the level shows how much depends on this choice.
const THRESHOLDS: [f32; 2] = [0.1, 0.25];
/// Few enough to leave the computer usable.
const WORKERS: usize = 5;

/// First frames of the events. The distances differ, so that every place within the pieces of
/// `atempo` and every rounding of the pictures occurs.
fn events() -> impl Iterator<Item = u32> {
    let mut next = 31;
    (0..).map_while(move |n: u32| {
        let event = next;
        next += 41 + n * 7 % 5;
        (event + 20 < FRAMES).then_some(event)
    })
}

#[derive(Clone, Copy)]
enum Beep {
    Sudden,
    /// Rises within 4 ms.
    Soft,
    Noise,
}

fn write_events(path: &Path, beep: Beep) {
    let length = EVENT as usize * SAMPLES_PER_FRAME;
    let mut sound = vec![[0.0; 2]; FRAMES as usize * SAMPLES_PER_FRAME];
    let mut seed = 1_u32;
    for event in events() {
        let start = event as usize * SAMPLES_PER_FRAME;
        for (n, sample) in sound[start..start + length].iter_mut().enumerate() {
            let wave = (n as f32 / 48.0 * std::f32::consts::TAU).sin() * 0.5;
            let value = match beep {
                Beep::Sudden => wave,
                Beep::Soft => wave * (n.min(length - n) as f32 / 192.0).min(1.0),
                Beep::Noise => {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
                }
            };
            *sample = [value; 2];
        }
    }
    let raw = path.with_extension("f32");
    clips::write_sound(&raw, &sound);
    let codec = match path.extension() {
        Some(ending) if ending == "wav" => "pcm_f32le",
        _ => "aac",
    };
    let [raw, path] = [&raw, path].map(|path| path.to_str().unwrap());
    let input = ["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", raw];
    clips::ffmpeg(&[&input[..], &["-c:a", codec, path]].concat(), &[]);
}

/// Frames by which every beep comes late, for both thresholds. Negative is early.
fn lateness(tools: &FfmpegTools, media: &MediaFile, start: u32, speed: u32) -> Vec<[f64; 2]> {
    let clip = Clip {
        id: 1,
        source: Source::Video {
            path: String::new(),
        },
        source_frames: FRAMES,
        start,
        end: FRAMES,
        speed,
        volume: 1.0,
        muted: false,
        crop: Crop::default(),
    };
    let cancel = CancelToken::new();
    let length = clip.length();
    let mut source = SoundSource::open(tools, media, start.into(), length, speed, &cancel).unwrap();
    let sound: Vec<Frame> = source.read_all().unwrap();
    // Place of a source frame in the result, in samples.
    let place = |frame: u32| {
        let frames = f64::from(frame.saturating_sub(start)) * 100.0 / f64::from(speed);
        ((frames * SAMPLES_PER_FRAME as f64) as usize).min(sound.len())
    };
    events()
        .filter(|event| *event >= start + 16)
        .map(|event| {
            let seen = (0..length)
                .find(|frame| clip.source_frame(*frame) >= event)
                .unwrap();
            assert!(clip.source_frame(seen) < event + EVENT);
            // Reaches neither the event before nor the one after.
            let from = place(event - 16);
            let near = &sound[from..place(event + 16)];
            THRESHOLDS.map(|threshold| {
                let onset = near.iter().position(|[left, _]| left.abs() > threshold);
                let onset = from + onset.expect("the beep is missing");
                onset as f64 / SAMPLES_PER_FRAME as f64 - seen as f64
            })
        })
        .collect()
}

/// Returns the lateness of all events at every speed, in order of size.
fn measure(
    tools: &FfmpegTools,
    folder: &Path,
    files: &[(&str, Beep)],
    starts: &[u32],
    speeds: &[u32],
) -> BTreeMap<u32, [Vec<f64>; 2]> {
    let mut jobs = Vec::new();
    for (name, beep) in files {
        let path = folder.join(name);
        write_events(&path, *beep);
        let media = inspect(tools, &path, &CancelToken::new()).unwrap();
        for start in starts {
            jobs.extend(speeds.iter().map(|speed| (media.clone(), *start, *speed)));
        }
    }
    let (jobs, found) = (Mutex::new(jobs), Mutex::new(BTreeMap::new()));
    let work = || {
        loop {
            let job = jobs.lock().unwrap().pop();
            let Some((media, start, speed)) = job else {
                return;
            };
            let late = lateness(tools, &media, start, speed);
            let mut found = found.lock().unwrap();
            let all: &mut [Vec<f64>; 2] = found.entry(speed).or_default();
            for (all, index) in all.iter_mut().zip(0..) {
                all.extend(late.iter().map(|late| late[index]));
            }
        }
    };
    thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(work);
        }
    });
    let mut found = found.into_inner().unwrap();
    for late in found.values_mut().flatten() {
        late.sort_by(f64::total_cmp);
    }
    found
}

/// Largest distance in either direction.
fn worst(late: &[f64]) -> f64 {
    late[0].abs().max(late[late.len() - 1].abs())
}

/// What is allowed at a speed, in frames.
fn limit(speed: u32) -> f64 {
    match speed {
        // Two steps of `atempo` spread the beeps over up to 3.5 frames. Shorter pieces would be
        // better at this, but they ruin low tones and chords.
        ..40 => 1.7,
        40..50 => 1.35,
        // Noise and soft beeps reach the thresholds a little after their start.
        100 => 0.15,
        _ => 1.0,
    }
}

fn table(found: &BTreeMap<u32, [Vec<f64>; 2]>) -> String {
    let mut table = String::from(
        "Bipin başı, parlamanın göründüğü ilk kareden kaç kare sonra (eksi: önce)\n\
         \x20 hız  olay | eşik 0,10: en az    orta  en çok | eşik 0,25: en az    orta  en çok | en büyük\n",
    );
    for (speed, late) in found {
        write!(table, "%{speed:<4} {:>5}", late[0].len()).unwrap();
        for late in late {
            let [least, middle, most] = [0, late.len() / 2, late.len() - 1].map(|at| late[at]);
            write!(table, " |        {least:>+8.2}{middle:>+8.2}{most:>+8.2}").unwrap();
        }
        let worst = worst(&late[0]).max(worst(&late[1]));
        writeln!(table, " | {worst:>8.2}").unwrap();
    }
    table
}

fn check(found: &BTreeMap<u32, [Vec<f64>; 2]>) {
    for (speed, late) in found {
        assert!(late[0].len() >= 24);
        for (late, threshold) in late.iter().zip(THRESHOLDS) {
            let (worst, limit) = (worst(late), limit(*speed));
            assert!(worst <= limit, "%{speed}, eşik {threshold}: {worst:.2}");
        }
    }
}

const SPEEDS: [u32; 12] = [25, 33, 50, 75, 90, 110, 125, 150, 175, 200, 300, 400];

#[test]
fn beeps_stay_with_their_flashes_at_every_speed() {
    let Some(tools) = folder::tools() else { return };
    clips::keep_ready();
    let folder = folder::folder("hızlar");
    let files = [("ani.wav", Beep::Sudden), ("yumusak.m4a", Beep::Soft)];
    let found = measure(&tools, &folder, &files, &[4, 7], &SPEEDS);
    println!("{}", table(&found));
    check(&found);
}

#[test]
#[ignore = "takes a minute; for changes to the tempo filters"]
fn long_measurement() {
    let Some(tools) = folder::tools() else { return };
    clips::keep_ready();
    let folder = folder::folder("bütün hızlar");
    let files = [
        ("ani.wav", Beep::Sudden),
        ("ani.m4a", Beep::Sudden),
        ("yumusak.wav", Beep::Soft),
        ("yumusak.m4a", Beep::Soft),
        ("gurultu.wav", Beep::Noise),
    ];
    let more = [
        40, 45, 49, 51, 55, 60, 67, 80, 85, 95, 99, 100, 101, 103, 105, 115, 120, 133, 140, 160,
        180, 190, 199, 201, 210, 225, 250, 275, 350, 399,
    ];
    let speeds = [&SPEEDS[..], &more].concat();
    let found = measure(&tools, &folder, &files, &[0, 7, 22, 101, 150], &speeds);
    let table = table(&found);
    println!("{table}");
    if let Some(kept) = std::env::var_os("SEKANS_SAMPLE_FOLDER") {
        fs::create_dir_all(&kept).unwrap();
        fs::write(Path::new(&kept).join("kayma-hizlar.txt"), table).unwrap();
    }
    check(&found);
}
