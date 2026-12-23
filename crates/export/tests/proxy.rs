//! Preview copies of videos and simulations with the real FFmpeg.

#[path = "support/clips.rs"]
mod clips;
#[path = "support/folder.rs"]
mod folder;
#[path = "support/game.rs"]
mod game;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use clips::{Timing, ffmpeg, flash_and_beep, number, onset, video};
use sekans_audio::{Frame, Score, mix, write_wav};
use sekans_export::media::{
    MediaFile, Proxy, ProxySource, SAMPLES_PER_FRAME, inspect, prune_proxies,
};
use sekans_export::{CancelToken, ExportError, FfmpegTools, draw_frames};
use sekans_render::Gpu;
use sekans_sim::Simulation;

const X264: &str = "-c:v libx264 -preset veryfast -pix_fmt yuv420p -bf 3 -g 50";

fn tools() -> Option<FfmpegTools> {
    let tools = folder::tools()?;
    clips::keep_ready();
    Some(tools)
}

fn open(tools: &FfmpegTools, path: &Path) -> MediaFile {
    inspect(tools, path, &CancelToken::new()).unwrap()
}

fn create(tools: &FfmpegTools, source: ProxySource, folder: &Path) -> Proxy {
    Proxy::create(tools, source, folder, &CancelToken::new(), &mut |_, _| {})
        .unwrap_or_else(|error| panic!("{error} {:?}", error.detail()))
}

fn sound_of(proxy: &mut Proxy) -> Vec<Frame> {
    let mut sound = vec![[1.0; 2]; proxy.frame_count() as usize * SAMPLES_PER_FRAME];
    proxy.read_sound(0, &mut sound).unwrap();
    sound
}

#[test]
fn frames_and_sound_are_those_of_the_video() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("vekil");
    let cache = folder.join("ara bellek");
    for (name, timing) in [("24.mp4", Timing::Fps(24, 1)), ("d.mkv", Timing::Variable)] {
        let path = folder.join(name);
        video(&path, 120, timing, X264);
        let media = open(&tools, &path);
        let mut proxy = create(&tools, ProxySource::Media(&media), &cache);
        assert_eq!(proxy.frame_count(), media.frames);
        assert_eq!((proxy.size(), proxy.has_sound()), ((320, 240), false));
        let mut rgba = Vec::new();
        // Backwards, because any order must work.
        for frame in (0..media.frames).rev().step_by(7) {
            proxy.read_frame(frame, &mut rgba).unwrap();
            assert_eq!(
                number(&rgba, proxy.size()),
                timing.shown(frame, 120),
                "{name} {frame}"
            );
        }
        proxy.read_frame(u64::MAX, &mut rgba).unwrap();
        assert_eq!(number(&rgba, proxy.size()), 119);
        assert!(
            sound_of(&mut proxy)
                .iter()
                .all(|sample| *sample == [0.0; 2])
        );
    }

    let path = folder.join("ses.mp4");
    let encode = format!("{X264} -c:a aac");
    flash_and_beep(&path, 200, 77, [0.0, 0.5], &encode);
    let media = open(&tools, &path);
    let mut proxy = create(&tools, ProxySource::Media(&media), &cache);
    let sound = sound_of(&mut proxy);
    assert!(proxy.has_sound());
    assert!(onset(&sound).abs_diff((77 + 30) * SAMPLES_PER_FRAME) < SAMPLES_PER_FRAME);
    let mut part = vec![[1.0; 2]; 1000];
    proxy.read_sound(86_000, &mut part).unwrap();
    assert_eq!(part, sound[86_000..87_000]);

    // The second time it is only opened, and a changed file gets its own.
    let first = proxy.path().to_path_buf();
    let mut reported = false;
    let source = ProxySource::Media(&media);
    Proxy::create(&tools, source, &cache, &CancelToken::new(), &mut |_, _| {
        reported = true
    })
    .unwrap();
    assert!(!reported);
    assert!(Proxy::find(source, &cache).unwrap().is_some());
    let found = Proxy::find_file(&path, &cache).unwrap();
    assert_eq!(found.unwrap().path(), first);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    let changed = open(&tools, &path);
    assert!(
        Proxy::find(ProxySource::Media(&changed), &cache)
            .unwrap()
            .is_none()
    );
    assert!(Proxy::find_file(&path, &cache).unwrap().is_none());
    let missing = Proxy::find_file(&path.with_extension("yok"), &cache);
    assert!(matches!(missing, Err(ExportError::MediaOpen { .. })));

    // Only complete files are proxies.
    let bytes = fs::read(&first).unwrap();
    for damaged in [&bytes[..bytes.len() - 1], &bytes[1..], &bytes[..30], &[]] {
        fs::write(&first, damaged).unwrap();
        assert!(matches!(
            Proxy::open(&first),
            Err(ExportError::ProxyInvalid(_))
        ));
        assert!(Proxy::find(source, &cache).unwrap().is_none());
    }
}

#[test]
fn colours_survive_the_copy() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("renk");
    let path = folder.join("renk.mp4");
    let filter = "color=0xC06020:s=1920x1080:r=30:d=0.2,format=rgb24,\
        scale=out_color_matrix=bt709,format=yuv420p,setparams=colorspace=unknown";
    let mut args = vec!["-f", "lavfi", "-i", filter];
    // No colour information, as in many screen recordings.
    args.extend(X264.split_whitespace());
    args.push(path.to_str().unwrap());
    ffmpeg(&args, &[]);
    let media = open(&tools, &path);
    let mut proxy = create(&tools, ProxySource::Media(&media), &folder);
    assert_eq!(proxy.size(), (1707, 960));
    let mut rgba = Vec::new();
    proxy.read_frame(3, &mut rgba).unwrap();
    for (value, wanted) in rgba[4 * 1707 * 400..].iter().zip([0xc0, 0x60, 0x20, 0xff]) {
        assert!(value.abs_diff(wanted) < 5, "{value} {wanted}");
    }
}

#[test]
fn a_simulation_looks_and_sounds_like_its_video() {
    let Some(tools) = tools() else { return };
    if let Err(error) = Gpu::headless() {
        folder::skip(&format!("ekran kartı açılamadı: {error}"));
        return;
    }
    let folder = folder::folder("oyun");
    let config = game::short_config();
    let mut reported = 0;
    let source = ProxySource::Simulation(&config);
    let mut proxy = Proxy::create(&tools, source, &folder, &CancelToken::new(), &mut |n, _| {
        reported = n;
    })
    .unwrap();
    assert_eq!((proxy.size(), reported), ((540, 960), proxy.frame_count()));

    let mut frame = 0;
    let mut small = Vec::new();
    let drawn = draw_frames(&config, &CancelToken::new(), |rgba| {
        if frame % 20 == 0 {
            proxy.read_frame(frame, &mut small).unwrap();
            let (mut sum, mut count) = (0, 0);
            for y in (0..960).step_by(3) {
                for x in (0..540).step_by(3) {
                    for channel in 0..3 {
                        let large = |dx, dy| {
                            u32::from(rgba[((y * 2 + dy) * 1080 + x * 2 + dx) * 4 + channel])
                        };
                        let mean = (large(0, 0) + large(1, 0) + large(0, 1) + large(1, 1)) / 4;
                        sum += mean.abs_diff(small[(y * 540 + x) * 4 + channel].into());
                        count += 1;
                    }
                }
            }
            let mean = f64::from(sum) / f64::from(count);
            assert!(mean < 3.0, "kare {frame}: {mean}");
        }
        frame += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(proxy.frame_count(), drawn);

    // The sound of the export, which plays the game a second time.
    let mut simulation = Simulation::from_config(&config).unwrap();
    let mut events = Vec::new();
    while !simulation.is_finished() {
        simulation.advance_frame(&mut events);
    }
    let score = Score::from_events(&events, simulation.video_time());
    let wav = folder.join("ses.wav");
    write_wav(&wav, &mix(&config.sound, &score).unwrap()).unwrap();
    let wav = fs::read(wav).unwrap();
    let expected: Vec<f32> = wav[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| f32::from(i16::from_le_bytes(*bytes)) / f32::from(i16::MAX))
        .collect();
    let sound = sound_of(&mut proxy);
    assert_eq!(sound.as_flattened(), expected);
}

#[test]
fn old_proxies_are_deleted_first_and_nothing_else() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("temizlik");
    let cache = folder.join("ara");
    let mut paths: Vec<PathBuf> = Vec::new();
    for number in 0..4 {
        let path = folder.join(format!("{number}.wav"));
        let args = ["-f", "lavfi", "-i", "sine=d=1", path.to_str().unwrap()];
        ffmpeg(&args, &[]);
        let media = open(&tools, &path);
        let mut proxy = create(&tools, ProxySource::Media(&media), &cache);
        assert_eq!((proxy.size(), proxy.frame_count()), ((0, 0), 60));
        assert!(proxy.read_frame(0, &mut Vec::new()).is_err());
        paths.push(proxy.path().to_path_buf());
        let age = Duration::from_secs(100 - number);
        let file = File::options().write(true).open(proxy.path()).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }
    let others = ["notlar.txt", "proxy-notlar.sekproxy"];
    for name in others {
        fs::write(cache.join(name), [0; 5000]).unwrap();
    }
    let leftover = cache.join("proxy-0123456789abcdef-1-0.partial.sekproxy");
    let working = cache.join("proxy-0123456789abcdef-1-1.partial.sekproxy");
    fs::write(&working, "x").unwrap();
    let file = File::create(&leftover).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(7200))
        .unwrap();
    drop(file);

    let size = fs::metadata(&paths[0]).unwrap().len();
    // The oldest is in use, the next two have to go.
    let left = prune_proxies(&cache, size * 2 + 100, &paths[..1]).unwrap();
    assert!(left <= size * 2 + 100);
    let there: Vec<_> = paths.iter().map(|path| path.exists()).collect();
    assert_eq!(there, [true, false, false, true]);
    assert!(others.iter().all(|name| cache.join(name).exists()));
    assert!(working.exists() && !leftover.exists());
    assert_eq!(prune_proxies(&folder.join("yok"), 0, &[]).unwrap(), 0);
}
