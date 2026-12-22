//! Whole exports with the real graphics device and FFmpeg. Skipped with a message without them.

#[path = "support/compare.rs"]
mod compare;
#[path = "support/folder.rs"]
mod folder;
mod support;

use std::fs;
use std::path::Path;
use std::process::Command;

use compare::{Difference, draw_both};
use sekans_audio::{Frame, SAMPLE_RATE, Score, mix};
use sekans_config::{
    APP_VERSION, ArmConfig, BallMultiplierConfig, BurstCondition, GameConfig, ProjectConfig,
    SpawnRule, styles,
};
use sekans_export::{
    CancelToken, ExportError, ExportJob, FfmpegTools, OutputFiles, Progress, Stage, export_video,
};
use sekans_render::Gpu;
use sekans_sim::{FRAMES_PER_SECOND, Simulation, Snapshot, TimedEvent};
use support::{DATE, decode};

/// `None` without FFmpeg or a graphics device.
fn equipment() -> Option<FfmpegTools> {
    let tools = folder::tools()?;
    if let Err(error) = Gpu::headless() {
        folder::skip(&format!("ekran kartı açılamadı: {error}"));
        return None;
    }
    Some(tools)
}

/// Reaches its goal after a few seconds.
fn short_config() -> ProjectConfig {
    ProjectConfig {
        app_version: "eski".into(),
        seed: 5,
        mode: GameConfig::BallMultiplier(BallMultiplierConfig {
            goal: 12,
            max_balls: 12,
            spawn_rule: SpawnRule::PlusThree,
            // Many balls soon, so that no two frames look the same.
            ball_cooldown: 0.25,
            // The sound of the burst is looked for below.
            burst_condition: BurstCondition::GoalReached,
            ball_radius: 20.0,
            arms: ArmConfig::new(styles::ALL[0], 20.0),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn job<'a>(config: &'a ProjectConfig, folder: &'a Path) -> ExportJob<'a> {
    ExportJob {
        config,
        folder,
        date: DATE,
    }
}

/// Every eighth pixel of every eighth row, as red, green and blue.
fn sample(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<{ 1080 * 4 }>()
        .0
        .iter()
        .step_by(8)
        .flat_map(|row| row.as_chunks::<4>().0.iter().step_by(8))
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect()
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    sum as f64 / a.len() as f64
}

/// Draws two videos side by side and compares them byte for byte. Returns samples of the frames.
fn draw_equal(config: &ProjectConfig, other: &ProjectConfig) -> Vec<Vec<u8>> {
    let mut samples = Vec::new();
    let mut differences = Vec::new();
    draw_both(config, other, |frame, a, b| {
        differences.extend(Difference::of(frame, a, b));
        samples.push(sample(a));
    });
    // All of them count, but the first few tell enough.
    let first: Vec<_> = differences
        .iter()
        .take(5)
        .map(ToString::to_string)
        .collect();
    assert!(
        differences.is_empty(),
        "{} / {} kare farklı\n{}",
        differences.len(),
        samples.len(),
        first.join("\n")
    );
    samples
}

fn partial_wav(folder: &Path) -> Vec<u8> {
    let names = folder::files(folder);
    let name = names.iter().find(|name| name.ends_with(".partial.wav"));
    fs::read(folder.join(name.unwrap())).unwrap()
}

fn decode_sound(path: &Path) -> Vec<Frame> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "f32le", "pipe:1"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let (samples, _) = output.stdout.as_chunks::<4>();
    let samples: Vec<f32> = samples.iter().map(|b| f32::from_le_bytes(*b)).collect();
    samples.as_chunks::<2>().0.to_vec()
}

/// How many samples `sound` lags behind `reference` around a second of the video.
fn lag(sound: &[Frame], reference: &[Frame], second: f64) -> i64 {
    const REACH: i64 = 1600;
    let start = (second * f64::from(SAMPLE_RATE)) as i64;
    let match_at = |lag: i64| -> f64 {
        (start..start + 9600)
            .filter_map(|n| {
                let a = reference.get(usize::try_from(n).ok()?)?;
                let b = sound.get(usize::try_from(n + lag).ok()?)?;
                Some(f64::from(a[0] * b[0]))
            })
            .sum()
    };
    (-REACH..=REACH)
        .max_by(|a, b| match_at(*a).total_cmp(&match_at(*b)))
        .unwrap()
}

#[test]
fn a_video_shows_and_plays_exactly_what_its_config_says() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("tam video");
    let config = short_config();
    let cancel = CancelToken::new();

    let mut stages: Vec<Progress> = Vec::new();
    let mut wav = Vec::new();
    let export = export_video(&tools, job(&config, &folder), &cancel, &mut |progress| {
        if progress.stage == Stage::Video && progress.frame == 0 {
            wav = partial_wav(&folder);
        }
        stages.push(progress);
    })
    .unwrap();
    let video = &export.video;
    println!("{}, {} kare", export.encoder, video.frames);

    // Progress: stages in order, every frame once.
    let count = |stage| stages.iter().filter(|p| p.stage == stage).count() as u64;
    assert_eq!(count(Stage::Simulation), video.frames);
    assert_eq!(count(Stage::Video), video.frames + 1);
    assert_eq!(stages.last().unwrap().stage, Stage::Finishing);
    let numbers = stages.iter().filter(|p| p.stage == Stage::Video);
    assert!(
        numbers
            .zip(0..)
            .all(|(p, n)| p.frame == n && p.total == Some(video.frames))
    );

    // The file is what platforms expect; sound and picture are equally long.
    let info = &video.info;
    let duration = video.frames as f64 / f64::from(FRAMES_PER_SECOND);
    assert!((info.video_duration - duration).abs() < 1e-3);
    let audio = info.audio.as_ref().unwrap();
    assert_eq!((audio.codec.as_str(), audio.sample_rate), ("aac", 48_000));
    assert!((audio.duration - duration).abs() < 1e-3, "{audio:?}");

    // Only the three files are left, and the JSON gives the same video again.
    assert_eq!(folder::files(&folder).len(), 3);
    let json = fs::read_to_string(&video.files.json).unwrap();
    let again = ProjectConfig::from_json(&json).unwrap();
    assert_eq!((again.app_version.as_str(), again.seed), (APP_VERSION, 5));
    let pictures = draw_equal(&config, &again);
    assert_eq!(pictures.len() as u64, video.frames);
    let mut wav_again = Vec::new();
    let error = export_video(&tools, job(&again, &folder), &cancel, &mut |progress| {
        if progress.stage == Stage::Video {
            wav_again = partial_wav(&folder);
            cancel.cancel();
        }
    });
    assert!(matches!(error, Err(ExportError::Cancelled)));
    assert!(wav.len() > 44 && wav == wav_again, "ses farklı");

    check_script(&video.script, duration);
    check_pictures(&video.files.mp4, &pictures);
    check_sound(&video.files.mp4, &config);
    check_background(&video.files.mp4, duration);
}

/// The dark background needs its fine grain, otherwise bands and blocks show. The flash of the
/// finale is where the encoder tends to lose it, so this looks at the time between the flash and
/// the end.
fn check_background(mp4: &Path, duration: f64) {
    const W: usize = 1080;
    const H: usize = 464;
    const BLOCK: usize = 8;
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{:.3}", duration - 1.2)])
        .arg("-i")
        .arg(mp4)
        .args(["-vf", "crop=1080:464:0:1456,extractplanes=y"])
        .args(["-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let pictures = output.stdout.as_chunks::<{ W * H }>().0.iter();
    assert!(pictures.len() > 60);
    let mut worst = 0.0_f64;
    for picture in pictures.step_by(10) {
        let flat = |x: usize, y: usize| {
            let first = picture[y * W + x];
            (y..y + BLOCK).all(|row| {
                let start = row * W + x;
                picture[start..start + BLOCK]
                    .iter()
                    .all(|&luma| luma == first)
            })
        };
        let blocks = (0..H)
            .step_by(BLOCK)
            .flat_map(|y| (0..W).step_by(BLOCK).map(move |x| (x, y)));
        let count = blocks.clone().filter(|&(x, y)| flat(x, y)).count();
        worst = worst.max(count as f64 / blocks.count() as f64);
    }
    println!("koyu zeminde düz blok oranı en çok %{:.0}", worst * 100.0);
    assert!(worst < 0.4, "{worst}");
}

fn check_script(script: &str, duration: f64) {
    let time = |seconds: f64| format!("00:{:04.1}", (seconds * 10.0).round() / 10.0);
    let end = time(duration);
    let expected = format!(
        "Video süresi: {end}\n\
         [00:00.0 - {end}] (Ekran yazısı) 12 topa ulaşabilir mi?\n\
         [00:00.0 - {end}] (Ekran yazısı) Her çarpma yeni bir top ekler\n\
         [{} - {end}] (Ekran yazısı) 12 TOPA ULAŞTI!\n\
         Konuşma: Yok\n",
        time(duration - 1.5)
    );
    assert_eq!(script, expected);
}

/// Every frame of the file must be the drawn frame with the same number and no other.
fn check_pictures(mp4: &Path, drawn: &[Vec<u8>]) {
    let (mut worst, mut told_apart) = (0.0_f64, 0);
    let decoded = decode(mp4, |index, rgba| {
        let index = index as usize;
        let picture = sample(rgba);
        let own = difference(&picture, &drawn[index]);
        worst = worst.max(own);
        for other in [index.wrapping_sub(1), index + 1] {
            let Some(other_picture) = drawn.get(other) else {
                continue;
            };
            // Pictures without movement cannot be told apart after compression.
            if difference(&drawn[index], other_picture) > 0.02 {
                let other_difference = difference(&picture, other_picture);
                assert!(
                    own < other_difference,
                    "kare {index}, {other} gibi görünüyor"
                );
                told_apart += 1;
            }
        }
    });
    println!("en büyük ortalama fark {worst:.2}, {told_apart} komşu ayırt edildi");
    assert_eq!(decoded, drawn.len() as u64);
    assert!(worst < 2.0, "{worst}");
    assert!(told_apart > drawn.len());
}

/// The first hit must be heard within one frame of the picture in which the ball is there, and the sound must not drift until the end.
fn check_sound(mp4: &Path, config: &ProjectConfig) {
    let mut simulation = Simulation::from_config(config).unwrap();
    let (mut events, mut snapshot) = (Vec::<TimedEvent>::new(), Snapshot::default());
    // Center of the first ball in every frame.
    let mut path = Vec::new();
    while !simulation.is_finished() {
        simulation.snapshot(&mut snapshot);
        path.push(snapshot.balls[0].center);
        simulation.advance_frame(&mut events);
    }
    let duration = simulation.video_time();
    let sound = decode_sound(mp4);
    assert_eq!(
        sound.len(),
        (duration * f64::from(SAMPLE_RATE)).round() as usize
    );

    let first = events.iter().find(|e| e.event.intensity > 0.05).unwrap();
    let hit = first.video_time;
    let seen = (hit * f64::from(FRAMES_PER_SECOND)).round() as usize;
    let ([x, y], [hit_x, hit_y]) = (path[seen], first.event.position);
    // A ball of 1600 px/s moves 27 px per frame.
    assert!((x - hit_x).hypot(y - hit_y) < snapshot.ball_radius + 27.0);
    let onset = sound
        .iter()
        .position(|frame| frame[0].abs() > 2e-3)
        .unwrap();
    let error = onset as f64 / f64::from(SAMPLE_RATE) - hit;
    println!("çarpma {hit:.4} s, ses farkı {:.2} ms", error * 1000.0);
    assert!(error.abs() < 1.0 / f64::from(FRAMES_PER_SECOND));

    let score = Score::from_events(&events, duration);
    let reference = mix(&config.sound, &score).unwrap();
    for second in [hit, duration - 3.0, duration - 2.0] {
        let lag = lag(&sound, &reference, second);
        assert!(lag.abs() <= 48, "{second} s: {lag} örnek kayma");
    }
}

#[test]
fn cancelling_leaves_nothing_at_any_stage() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("aşama iptali");
    let config = short_config();
    for (stage, frame) in [
        (Stage::Simulation, 30),
        (Stage::Sound, 0),
        (Stage::Video, 0),
        (Stage::Video, 60),
    ] {
        let cancel = CancelToken::new();
        let result = export_video(&tools, job(&config, &folder), &cancel, &mut |progress| {
            if progress.stage == stage && progress.frame == frame {
                assert_eq!(folder::files(&folder).len(), 2);
                cancel.cancel();
            }
        });
        assert!(
            matches!(result, Err(ExportError::Cancelled)),
            "{stage}: {result:?}"
        );
        // FFmpeg keeps its file open in a way that prevents deletion, so it is gone as well.
        assert!(folder::files(&folder).is_empty(), "{stage}");
    }
    // The number of the cancelled exports is free again.
    let next = OutputFiles::reserve(&folder, "top-katlama", DATE).unwrap();
    assert!(
        next.wav_path()
            .ends_with("top-katlama_2026-12-22_001.partial.wav")
    );
}

#[test]
fn a_panic_becomes_an_error_and_leaves_nothing() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("çökme");
    let config = short_config();
    for stage in [Stage::Simulation, Stage::Video, Stage::Finishing] {
        let cancel = CancelToken::new();
        let result = export_video(&tools, job(&config, &folder), &cancel, &mut |progress| {
            assert!(
                progress.stage != stage || progress.frame < 40,
                "beklenen panik"
            );
        });
        let error = result.unwrap_err();
        assert!(matches!(error, ExportError::Crashed(_)), "{error}");
        assert!(error.to_string().contains("beklenmedik biçimde durdu"));
        assert!(error.detail().unwrap().contains("beklenen panik"));
        assert!(folder::files(&folder).is_empty(), "{stage}");
    }
}

#[test]
fn a_bad_config_is_explained_before_anything_is_created() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("bozuk ayar");
    let mut config = short_config();
    let GameConfig::BallMultiplier(game) = &mut config.mode;
    game.goal = 0;
    let target = folder.join("yeni");
    let cancel = CancelToken::new();
    let error = export_video(&tools, job(&config, &target), &cancel, &mut |_| {}).unwrap_err();
    assert!(matches!(error, ExportError::Config(_)), "{error}");
    assert!(!target.exists());
}
