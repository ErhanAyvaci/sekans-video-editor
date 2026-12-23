//! Whole exports of editor projects with the real graphics device and FFmpeg. Skipped with a
//! message without them.
//!
//! `SEKANS_SAMPLE_FOLDER` keeps the video of the first test and what was measured in it.

#[path = "support/clips.rs"]
mod clips;
#[path = "support/folder.rs"]
mod folder;
#[path = "support/game.rs"]
mod game;
mod support;

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use sekans_audio::Frame;
use sekans_config::ProjectConfig;
use sekans_export::media::SAMPLES_PER_FRAME;
use sekans_export::project::simulation_sound;
use sekans_export::{
    CancelToken, Export, ExportError, FfmpegTools, Progress, ProjectJob, Stage, draw_frames,
    export_project,
};
use sekans_project::{Project, SoundKind, SoundLayer, Source, TextLayer};
use sekans_render::Gpu;
use sekans_sim::Simulation;
use support::{DATE, decode};

/// `None` without FFmpeg or a graphics device.
fn equipment() -> Option<FfmpegTools> {
    let tools = folder::tools()?;
    clips::keep_ready();
    if let Err(error) = Gpu::headless() {
        folder::skip(&format!("ekran kartı açılamadı: {error}"));
        return None;
    }
    Some(tools)
}

fn export(
    tools: &FfmpegTools,
    project: &Project,
    folder: &Path,
    cancel: &CancelToken,
    mut progress: impl FnMut(Progress) + Send,
) -> Result<Export, ExportError> {
    let job = ProjectJob {
        project,
        folder,
        date: DATE,
    };
    export_project(tools, job, cancel, &mut progress)
}

fn video(path: &Path) -> Source {
    Source::Video {
        path: path.to_str().unwrap().to_owned(),
    }
}

/// Whether a frame of [`flashes`] is white.
fn is_flash(frame: u32) -> bool {
    (30..36).contains(&(frame % 60))
}

/// Black pictures that turn white for 0.1 s at the frames 30, 90, 150 and so on, each time with a
/// beep of the same length.
fn flashes(path: &Path, frames: u32) {
    let pictures = format!(
        "color=black:s=320x240:r=60,drawbox=enable='between(mod(n,60),30,35)':color=white:t=fill,\
         trim=end_frame={frames}"
    );
    let sound = format!(
        "aevalsrc='if(between(mod(t,1),0.5,0.6),0.5*sin(2*PI*1000*(mod(t,1)-0.5)),0)\
         |if(between(mod(t,1),0.5,0.6),0.5*sin(2*PI*1000*(mod(t,1)-0.5)),0)':s=48000:d={}",
        f64::from(frames) / 60.0
    );
    let mut args = vec!["-f", "lavfi", "-i", &pictures, "-f", "lavfi", "-i", &sound];
    args.extend(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt"]);
    args.extend(["yuv420p", "-c:a", "aac", path.to_str().unwrap()]);
    clips::ffmpeg(&args, &[]);
}

fn game_length(config: &ProjectConfig) -> u32 {
    let mut simulation = Simulation::from_config(config).unwrap();
    let mut events = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    simulation.frame() as u32
}

fn decode_sound(path: &Path) -> Vec<Frame> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-f", "f32le", "pipe:1"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let samples = output.stdout.as_chunks::<4>().0.iter();
    let samples: Vec<f32> = samples.map(|bytes| f32::from_le_bytes(*bytes)).collect();
    samples.as_chunks::<2>().0.to_vec()
}

/// Loudness of the sound from one frame to another.
fn level(sound: &[Frame], frames: std::ops::Range<usize>) -> f32 {
    let part = &sound[frames.start * SAMPLES_PER_FRAME..frames.end * SAMPLES_PER_FRAME];
    (part.iter().map(|[left, _]| left * left).sum::<f32>() / part.len() as f32).sqrt()
}

/// Every sixteenth pixel of every sixteenth row, in grey.
fn sample(rgba: &[u8]) -> Vec<i32> {
    let rows = rgba.as_chunks::<{ 1080 * 4 }>().0.iter().step_by(16);
    rows.flat_map(|row| row.as_chunks::<4>().0.iter().step_by(16))
        .map(|[r, g, b, _]| (i32::from(*r) + i32::from(*g) + i32::from(*b)) / 3)
        .collect()
}

fn difference(a: &[i32], b: &[i32]) -> i32 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum()
}

/// Frames of the video that start afresh.
fn key_frames(path: &Path) -> BTreeSet<u64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args(["packet=pts_time,flags", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines()
        .filter_map(|line| line.split_once(','))
        .filter(|(_, flags)| flags.starts_with('K'))
        .map(|(time, _)| (time.parse::<f64>().unwrap() * 60.0).round() as u64)
        .collect()
}

#[test]
fn picture_and_sound_stay_together_in_cut_and_stretched_clips() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("kayma");
    let source = folder.join("parlama ve bip.mp4");
    flashes(&source, 240);
    let config = Arc::new(game::short_config());
    let game_length = game_length(&config);

    let mut project = Project::new("Kayma");
    let mut add = |source: Source, length, from, to, speed| {
        let index = project.clips().len();
        let id = project.add_clip(index, source, length).unwrap();
        project.trim_clip(id, from, to).unwrap();
        project.set_clip_speed(id, speed).unwrap();
    };
    add(video(&source), 240, 40, 170, 100);
    add(
        Source::Simulation(Arc::clone(&config)),
        game_length,
        60,
        200,
        100,
    );
    add(video(&source), 240, 70, 240, 50);
    // From an odd frame the first picture of a flash is left out.
    add(video(&source), 240, 4, 240, 200);
    add(video(&source), 240, 5, 240, 200);
    add(video(&source), 240, 7, 240, 150);
    // Just before a flash.
    project.split_clip(48).unwrap();
    let sources: BTreeSet<_> = project.clips().iter().map(|clip| clip.start).collect();
    assert_eq!(sources, BTreeSet::from([4, 5, 7, 40, 60, 70, 88]));

    let target = folder.join("çıktı");
    let result = export(&tools, &project, &target, &CancelToken::new(), |_| {}).unwrap();
    let total = project.duration();
    assert_eq!(result.video.frames, total);
    let mp4 = &result.video.files.mp4;

    // First frame of every flash, from the project and from the file.
    let mut expected = Vec::new();
    let mut before = None;
    for frame in 0..total {
        let shown = project.clip_at(frame).unwrap();
        let is_white =
            matches!(shown.clip.source, Source::Video { .. }) && is_flash(shown.source_frame);
        let flash = is_white.then_some((shown.clip.id, shown.source_frame / 60));
        if flash.is_some() && flash != before {
            expected.push((frame, shown.clip.speed));
        }
        before = flash;
    }
    assert_eq!(expected.len(), 2 + 3 + 4 + 4 + 4);

    let (game_start, clip) = project.clip_starts().nth(2).unwrap();
    let game_frames = game_start..game_start + clip.length();
    let first = u64::from(clip.start);
    let mut own = Vec::new();
    draw_frames(&config, &CancelToken::new(), |rgba| {
        own.push(sample(rgba));
        Ok(())
    })
    .unwrap();
    let (mut seen, mut was_white, mut told_apart) = (Vec::new(), false, 0);
    decode(mp4, |frame, rgba| {
        if game_frames.contains(&frame) {
            let picture = sample(rgba);
            let at = (first + frame - game_start) as usize;
            for other in [at - 1, at + 1] {
                // Pictures without movement cannot be told apart after compression.
                if difference(&own[at], &own[other]) > 2000 {
                    assert!(
                        difference(&picture, &own[at]) < difference(&picture, &own[other]),
                        "kare {frame}"
                    );
                    told_apart += 1;
                }
            }
            was_white = false;
            return;
        }
        let is_white = rgba[(960 * 1080 + 540) * 4] > 128;
        if is_white && !was_white {
            seen.push(frame);
        }
        was_white = is_white;
    });
    let wanted: Vec<u64> = expected.iter().map(|(frame, _)| *frame).collect();
    assert_eq!(seen, wanted);
    println!("oyun: {told_apart} komşu kare ayırt edildi");
    assert!(told_apart > 50);

    let sound = decode_sound(mp4);
    assert_eq!(sound.len(), total as usize * SAMPLES_PER_FRAME);
    let mut report = format!("{}\n", result.encoder);
    let mut worst = 0.0_f64;
    for (frame, speed) in &expected {
        let from = (*frame as usize).saturating_sub(8) * SAMPLES_PER_FRAME;
        let onset = from + clips::onset(&sound[from..]);
        let late = onset as f64 / SAMPLES_PER_FRAME as f64 - *frame as f64;
        worst = worst.max(late.abs());
        writeln!(
            report,
            "hız %{speed}: parlama {frame}. karede, bip {late:+.2} kare sonra"
        )
        .unwrap();
    }
    // The sound of the game: how far it lies from its own place.
    let played = simulation_sound(&config, clip.start, clip.length(), 100, &CancelToken::new());
    let played = played.unwrap();
    let at = game_start as i64 * SAMPLES_PER_FRAME as i64;
    let agreement = |lag: i64| -> f64 {
        let pairs = played.iter().zip((at + lag) as usize..);
        pairs.map(|(a, n)| f64::from(a[0] * sound[n][0])).sum()
    };
    let lag = (-1600..=1600)
        .max_by(|a, b| agreement(*a).total_cmp(&agreement(*b)))
        .unwrap();
    writeln!(report, "oyun: ses {:+.2} kare kaymış", lag as f64 / 800.0).unwrap();
    worst = worst.max(lag.abs() as f64 / 800.0);
    writeln!(report, "en büyük kayma {worst:.2} kare").unwrap();
    println!("{report}");
    assert!(worst <= 1.0);

    let keys = key_frames(mp4);
    for (start, _) in project.clip_starts() {
        assert!(keys.contains(&start), "{start}: {keys:?}");
    }

    if let Some(kept) = std::env::var_os("SEKANS_SAMPLE_FOLDER") {
        let kept = Path::new(&kept);
        fs::create_dir_all(kept).unwrap();
        fs::copy(mp4, kept.join("kayma.mp4")).unwrap();
        fs::write(kept.join("kayma.txt"), report).unwrap();
    }
}

#[test]
fn music_voice_and_texts_come_where_they_belong() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("müzik");
    let [picture, music, voice] =
        ["görüntü.mp4", "müzik.f32.wav", "ses.wav"].map(|name| folder.join(name));
    flashes(&picture, 120);
    for (path, tone) in [
        (&music, "sine=440:r=48000:d=4,volume=4"),
        // Silent for half a second.
        (&voice, "sine=880:r=48000:d=1.5,volume=4,adelay=500:all=1"),
    ] {
        clips::ffmpeg(&["-f", "lavfi", "-i", tone, path.to_str().unwrap()], &[]);
    }

    let mut project = Project::new("Müzik");
    let clip = project.add_clip(0, video(&picture), 120).unwrap();
    project.set_clip_muted(clip, true).unwrap();
    let sound = |kind, path: &Path, frames, start| {
        SoundLayer::new(kind, path.to_str().unwrap(), frames, start)
    };
    let mut quiet = sound(SoundKind::Music, &music, 240, 10);
    (quiet.source_end, quiet.volume) = (50, 0.5);
    project.add_sound(quiet).unwrap();
    let mut loud = sound(SoundKind::Music, &music, 240, 60);
    (loud.source_start, loud.volume, loud.fade_out) = (100, 1.0, 30);
    loud.source_end = 160;
    project.add_sound(loud).unwrap();
    let mut said = sound(SoundKind::Voice, &voice, 120, 40);
    // The silence at its start is cut off.
    (said.source_start, said.source_end) = (30, 40);
    said.transcript = "Merhaba millet".to_owned();
    project.add_sound(said).unwrap();
    // Nobody hears this one, so it may be missing.
    let mut unheard = sound(SoundKind::Music, &folder.join("yok.wav"), 50, 0);
    unheard.volume = 0.0;
    project.add_sound(unheard).unwrap();
    project.add_text(TextLayer::new("Başlık", 30, 60)).unwrap();

    let target = folder.join("çıktı");
    let mut stages = Vec::new();
    let result = export(&tools, &project, &target, &CancelToken::new(), |progress| {
        stages.push(progress);
    })
    .unwrap();
    let video = &result.video;
    assert_eq!(folder::files(&target).len(), 3);
    let name = video.files.mp4.file_name().unwrap();
    assert_eq!(name, "duzenleme_2026-12-22_001.mp4");
    let json = fs::read_to_string(&video.files.json).unwrap();
    assert_eq!(Project::from_json(&json).unwrap(), project);
    assert_eq!(
        video.script,
        "Video süresi: 00:02.0\n\
         [00:00.5 - 00:01.5] (Ekran yazısı) Başlık\n\
         [00:00.7 - 00:00.8] Konuşma: Merhaba millet\n"
    );

    let count = |stage| stages.iter().filter(|p| p.stage == stage).count() as u64;
    assert_eq!(count(Stage::Simulation), 0);
    assert!(count(Stage::Sound) >= 2);
    assert_eq!(count(Stage::Video), 121);
    assert_eq!(stages.last().unwrap().stage, Stage::Finishing);
    assert!(stages.iter().all(|p| p.total == Some(120)));

    let sound = decode_sound(&video.files.mp4);
    let tone = 0.5 / 2.0_f32.sqrt();
    let is = |frames: std::ops::Range<usize>, wanted: f32| {
        let level = level(&sound, frames.clone());
        assert!(
            (level - wanted).abs() < 0.02,
            "{frames:?}: {level} yerine {wanted}"
        );
    };
    is(0..9, 0.0);
    is(12..39, tone * 0.5);
    // Together with the voice.
    is(41..49, tone * 1.25_f32.sqrt());
    is(51..59, tone * 0.5);
    is(61..89, tone);
    // The fade ends in silence.
    assert!(level(&sound, 100..105) > level(&sound, 110..115));
    assert!(level(&sound, 119..120) < 0.02);

    // The text lies on the picture while it is due, and only then.
    let mut with_text = Vec::new();
    decode(&video.files.mp4, |frame, rgba| {
        let picture = sample(rgba);
        let bright = picture.iter().filter(|grey| **grey > 200).count();
        if (1..picture.len() / 2).contains(&bright) {
            with_text.push(frame);
        }
    });
    let expected: Vec<u64> = (30..90).filter(|frame| !is_flash(*frame as u32)).collect();
    assert_eq!(with_text, expected);
}

/// Pictures with sound, then a game, then the pictures again.
fn mixed_project(source: &Path) -> Project {
    let config = Arc::new(game::short_config());
    let length = game_length(&config);
    let mut project = Project::new("");
    project.add_clip(0, video(source), 60).unwrap();
    let game = Source::Simulation(config);
    let game = project.add_clip(1, game, length).unwrap();
    project.trim_clip(game, 30, 60).unwrap();
    project.add_clip(2, video(source), 60).unwrap();
    project
}

#[test]
fn cancelling_leaves_nothing_at_any_stage() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("iptal");
    let source = folder.join("a.mp4");
    flashes(&source, 60);
    let project = mixed_project(&source);
    let target = folder.join("çıktı");
    for (stage, frame) in [
        (Stage::Simulation, 30),
        (Stage::Sound, 0),
        (Stage::Sound, 60),
        (Stage::Video, 0),
        (Stage::Video, 100),
        (Stage::Finishing, 150),
    ] {
        let cancel = CancelToken::new();
        let mut reached = false;
        let result = export(&tools, &project, &target, &cancel, |progress| {
            if progress.stage == stage && progress.frame == frame {
                reached = true;
                cancel.cancel();
            }
        });
        assert!(reached, "{stage} {frame}");
        assert!(
            matches!(result, Err(ExportError::Cancelled)),
            "{stage}: {result:?}"
        );
        assert!(folder::files(&target).is_empty(), "{stage} {frame}");
    }
    // Not even the folder if it was too late from the start.
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = export(&tools, &project, &folder.join("yeni"), &cancel, |_| {});
    assert!(matches!(result, Err(ExportError::Cancelled)));
    assert!(!folder.join("yeni").exists());
}

#[test]
fn a_file_that_breaks_on_the_way_is_named_and_leaves_nothing() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("bozulan");
    let target = folder.join("çıktı");
    for stage in [Stage::Simulation, Stage::Video] {
        let [first, second] = ["ilk.mp4", "ikinci.mp4"].map(|name| folder.join(name));
        flashes(&first, 60);
        flashes(&second, 60);
        let mut project = mixed_project(&first);
        let index = project.clips().len();
        project.add_clip(index, video(&second), 60).unwrap();
        let cancel = CancelToken::new();
        let result = export(&tools, &project, &target, &cancel, |progress| {
            if progress.stage == stage && progress.frame == 5 {
                fs::write(&second, "artık video değil").unwrap();
            }
        });
        let error = result.unwrap_err();
        assert!(matches!(error, ExportError::MediaChanged(_)), "{error}");
        assert!(error.to_string().contains("ikinci.mp4"), "{error}");
        assert!(folder::files(&target).is_empty(), "{stage}");
    }

    // The list of pictures is intact, so this only shows when they are read.
    let damaged = folder.join("yarısı bozuk.mp4");
    flashes(&damaged, 240);
    let mut bytes = fs::read(&damaged).unwrap();
    let start = bytes.windows(4).position(|name| name == b"mdat").unwrap() + 4;
    let end = bytes.windows(4).position(|name| name == b"moov").unwrap() - 4;
    assert!(start < end);
    bytes[start + (end - start) / 4..end].fill(0xff);
    fs::write(&damaged, bytes).unwrap();
    for is_muted in [false, true] {
        let mut project = Project::new("");
        let clip = project.add_clip(0, video(&damaged), 240).unwrap();
        project.set_clip_muted(clip, is_muted).unwrap();
        let result = export(&tools, &project, &target, &CancelToken::new(), |_| {});
        let error = result.unwrap_err();
        println!("ses kapalı: {is_muted}: {error}");
        assert!(error.to_string().contains("yarısı bozuk.mp4"), "{error}");
        assert!(folder::files(&target).is_empty());
    }
}

#[test]
fn unusable_projects_are_explained_before_anything_is_created() {
    let Some(tools) = equipment() else { return };
    let folder = folder::folder("kullanılamaz");
    let target = folder.join("yeni");
    let source = folder.join("a.mp4");
    flashes(&source, 60);
    let explain = |project: &Project| {
        let mut started = false;
        let result = export(&tools, project, &target, &CancelToken::new(), |_| {
            started = true
        });
        assert!(!target.exists() && !started);
        result.unwrap_err()
    };

    let error = explain(&Project::new(""));
    assert!(matches!(error, ExportError::EmptyProject), "{error}");

    let mut project = Project::new("");
    project
        .add_clip(0, video(&folder.join("yok.mp4")), 60)
        .unwrap();
    let error = explain(&project);
    assert!(matches!(error, ExportError::MediaOpen { .. }), "{error}");
    assert!(error.to_string().contains("yok.mp4"), "{error}");

    // As if it had been replaced by a shorter one.
    let mut project = Project::new("");
    project.add_clip(0, video(&source), 90).unwrap();
    let error = explain(&project);
    assert!(matches!(error, ExportError::MediaChanged(_)), "{error}");

    fs::write(folder.join("metin.mp4"), "video değil").unwrap();
    let mut project = Project::new("");
    project.add_clip(0, video(&source), 60).unwrap();
    let path = folder.join("metin.mp4");
    let sound = SoundLayer::new(SoundKind::Music, path.to_str().unwrap(), 60, 0);
    project.add_sound(sound).unwrap();
    let error = explain(&project);
    assert!(error.to_string().contains("metin.mp4"), "{error}");

    let mut project = Project::new("");
    project.add_clip(0, video(&source), 2_000_000).unwrap();
    let error = explain(&project);
    assert!(matches!(error, ExportError::TooLong { .. }), "{error}");
}
