//! Reading of foreign videos and sounds with the real FFmpeg, which also makes the samples.

#[path = "support/clips.rs"]
mod clips;
#[path = "support/folder.rs"]
mod folder;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use clips::{Timing, ffmpeg, flash_and_beep, number, onset, video, write_sound};
use sekans_audio::Frame;
use sekans_export::media::{
    FrameSource, MediaFile, Proxy, ProxySource, SAMPLES_PER_FRAME, SoundSource, inspect,
};
use sekans_export::{CancelToken, ExportError, FfmpegTools};

const X264: &str = "-c:v libx264 -preset veryfast -pix_fmt yuv420p -bf 3 -b_strategy 0 -g 50";
const FULL: (u32, u32) = (u32::MAX, u32::MAX);
const FLASH: usize = (1 << 12) - 1;

fn tools() -> Option<FfmpegTools> {
    let tools = folder::tools()?;
    clips::keep_ready();
    Some(tools)
}

fn open(tools: &FfmpegTools, path: &Path) -> MediaFile {
    inspect(tools, path, &CancelToken::new())
        .unwrap_or_else(|error| panic!("{}: {error} {:?}", path.display(), error.detail()))
}

/// Numbers of the pictures in a range.
fn numbers(tools: &FfmpegTools, media: &MediaFile, frames: std::ops::Range<u64>) -> Vec<usize> {
    let mut source = FrameSource::open(tools, media, frames, FULL, &CancelToken::new()).unwrap();
    let (mut rgba, mut numbers) = (Vec::new(), Vec::new());
    while source.read(&mut rgba).unwrap() {
        numbers.push(number(&rgba, source.size()));
    }
    numbers
}

fn sound(tools: &FfmpegTools, media: &MediaFile, from: u64, frames: u64, speed: u32) -> Vec<Frame> {
    let cancel = CancelToken::new();
    let mut source = SoundSource::open(tools, media, from, frames, speed, &cancel).unwrap();
    let sound = source.read_all().unwrap();
    assert_eq!(sound.len() as u64, frames * SAMPLES_PER_FRAME as u64);
    sound
}

/// Always the same sequence, so that a failure can be repeated.
fn random(seed: &mut u64, below: u64) -> u64 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    (*seed >> 33) % below
}

#[test]
fn every_frame_shows_the_right_picture() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("kareler");
    const HEVC: &str = "-c:v libx265 -preset ultrafast -pix_fmt yuv420p -tag:v hvc1 \
        -x265-params log-level=error:keyint=40:bframes=3:open-gop=1";
    let mp4 = format!("{X264} -movflags +faststart");
    let cases = [
        ("24.mp4", 170, Timing::Fps(24, 1), mp4.as_str()),
        ("25.mov", 170, Timing::Fps(25, 1), X264),
        ("2997.mp4", 200, Timing::Fps(30_000, 1001), X264),
        ("30.mp4", 200, Timing::Fps(30, 1), HEVC),
        ("60.mp4", 400, Timing::Fps(60, 1), X264),
        ("60.mkv", 400, Timing::Fps(60, 1), X264),
        ("120.mp4", 500, Timing::Fps(120, 1), X264),
        ("degisken.mp4", 170, Timing::Variable, X264),
        ("degisken.mkv", 170, Timing::Variable, X264),
        ("30.ts", 300, Timing::Fps(30, 1), X264),
        ("30.avi", 200, Timing::Fps(30, 1), X264),
        (
            "50.webm",
            200,
            Timing::Fps(50, 1),
            "-c:v libvpx -deadline realtime -cpu-used 8 -b:v 1M -g 50",
        ),
    ];
    thread::scope(|scope| {
        for (name, count, timing, encode) in cases {
            let (tools, folder) = (&tools, &folder);
            scope.spawn(move || {
                let path = folder.join(name);
                video(&path, count, timing, encode);
                let media = open(tools, &path);
                let expected = |frame| timing.shown(frame, count);

                let all = numbers(tools, &media, 0..u64::MAX);
                assert_eq!(all.len() as u64, media.frames, "{name}");
                for (frame, shown) in (0..).zip(&all) {
                    assert_eq!(*shown, expected(frame), "{name} kare {frame}");
                }
                // The last picture is there, and as long as the others. At 120 FPS every other
                // picture is left out.
                let last = if name == "120.mp4" {
                    count - 2
                } else {
                    count - 1
                };
                assert_eq!(all.last(), Some(&last), "{name}");
                if let Timing::Fps(num, den) = timing {
                    let length = count as f64 * 60.0 * f64::from(den) / f64::from(num);
                    assert!(
                        (media.frames as f64 - length).abs() <= 1.0,
                        "{name} {length}"
                    );
                }

                let mut seed = 7;
                let mut starts: Vec<_> = (0..4).map(|_| random(&mut seed, media.frames)).collect();
                starts.extend([1, media.frames - 1]);
                for from in starts {
                    let end = (from + 3).min(media.frames);
                    let wanted: Vec<_> = (from..end).map(expected).collect();
                    let read = numbers(tools, &media, from..end);
                    assert_eq!(read, wanted, "{name} kare {from}");
                }
                assert!(numbers(tools, &media, media.frames..u64::MAX).is_empty());
            });
        }
    });
}

/// Phones cut videos without encoding them again. The file still holds the pictures before the
/// cut and says that they are not to be shown.
#[test]
fn a_cut_video_starts_at_the_cut() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("kırpılmış");
    let (whole, cut) = (folder.join("tam.mp4"), folder.join("kesik.mp4"));
    let encode = format!("{X264} -c:a aac");
    flash_and_beep(&whole, 300, 200, [0.0; 2], &encode);
    let (from, to) = (whole.to_str().unwrap(), cut.to_str().unwrap());
    ffmpeg(&["-ss", "1.25", "-i", from, "-c", "copy", to], &[]);
    let media = open(&tools, &cut);
    assert_eq!(media.frames, 225);
    let all = numbers(&tools, &media, 0..225);
    let wanted: Vec<_> = (75..300)
        .map(|n| if n == 200 { FLASH } else { n })
        .collect();
    assert_eq!(all, wanted);
    for from in [1, 20, 60, 130, 224] {
        assert_eq!(
            numbers(&tools, &media, from..from + 1),
            all[from as usize..][..1]
        );
    }
    let heard = onset(&sound(&tools, &media, 100, 100, 100));
    assert!(heard.abs_diff(25 * SAMPLES_PER_FRAME) <= SAMPLES_PER_FRAME);
}

#[test]
fn pictures_are_upright_and_have_square_pixels() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("boyutlar");
    let path = |name: &str| folder.join(name).to_str().unwrap().to_owned();
    // Red at the top left, the rest blue.
    let source = "color=blue:s=320x240:r=30:d=0.5,format=rgb24,drawbox=w=160:h=120:c=red:t=fill";
    let make = |name: &str, filter: &str, encode: &str| {
        let filter = format!("{source}{filter}");
        let (path, mut args) = (path(name), vec!["-f", "lavfi", "-i", &filter]);
        args.extend(encode.split_whitespace());
        args.push(&path);
        ffmpeg(&args, &[]);
    };
    make("duz.mp4", "", X264);
    let ffv1 = "-c:v ffv1 -pix_fmt yuv420p";
    make("tek.mkv", ",scale=321:241", ffv1);
    make("genis.mp4", ",setsar=2/1", X264);
    let turn = |angle: &str, input: &str, output: &str| {
        let (input, output) = (path(input), path(output));
        ffmpeg(
            &[
                "-display_rotation",
                angle,
                "-i",
                &input,
                "-c",
                "copy",
                &output,
            ],
            &[],
        );
    };
    turn("90", "duz.mp4", "sol.mp4");
    turn("-90", "duz.mp4", "sag.mov");
    turn("180", "duz.mp4", "ters.mp4");
    turn("90", "genis.mp4", "genis-sol.mp4");

    // The corner that is red, as left/right and top/bottom.
    let check = &|(name, size, corner): (&str, (u32, u32), (u32, u32))| {
        let media = open(&tools, &folder.join(name));
        let video = media.video.as_ref().unwrap();
        assert_eq!((video.width, video.height), size, "{name}");
        assert_eq!((media.frames, media.has_sound), (30, false), "{name}");
        for (cover, scaled) in [(FULL, size), ((size.0 / 2, 10), (size.0 / 2, 0))] {
            let cancel = CancelToken::new();
            let mut source = FrameSource::open(&tools, &media, 7..8, cover, &cancel).unwrap();
            let (width, height) = source.size();
            assert_eq!(width, scaled.0, "{name}");
            assert!(
                (width * size.1).abs_diff(height * size.0) <= size.0,
                "{name}"
            );
            let mut rgba = Vec::new();
            assert!(source.read(&mut rgba).unwrap());
            for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = (height * (1 + 2 * y) / 4 * width + width * (1 + 2 * x) / 4) as usize * 4;
                let red = (x, y) == corner;
                let wanted = if red {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                for (value, wanted) in rgba[at..at + 4].iter().zip(wanted) {
                    assert!(
                        value.abs_diff(wanted) < 8,
                        "{name} {x} {y}: {:?}",
                        &rgba[at..at + 4]
                    );
                }
            }
            assert!(!source.read(&mut rgba).unwrap());
        }
    };
    let cases = [
        ("duz.mp4", (320, 240), (0, 0)),
        ("tek.mkv", (321, 241), (0, 0)),
        ("genis.mp4", (640, 240), (0, 0)),
        ("sol.mp4", (240, 320), (0, 1)),
        ("sag.mov", (240, 320), (1, 0)),
        ("ters.mp4", (320, 240), (1, 1)),
        ("genis-sol.mp4", (240, 640), (0, 1)),
    ];
    thread::scope(|scope| {
        for case in cases {
            scope.spawn(move || check(case));
        }
    });
}

#[test]
fn hdr_colours_are_not_pale() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("hdr");
    const COLORS: [[u8; 3]; 4] = [[192, 32, 32], [32, 160, 64], [48, 80, 208], [128, 128, 128]];
    thread::scope(|scope| {
        for transfer in ["smpte2084", "arib-std-b67"] {
            let (tools, folder) = (&tools, &folder);
            scope.spawn(move || {
                let path = folder.join(format!("{transfer}.mp4"));
                // An ordinary picture with its white at 203 nits.
                let rgb: Vec<u8> = (0..64 * 256 * 10)
                    .flat_map(|pixel| COLORS[pixel % 256 / 64])
                    .collect();
                let filter = format!(
                    "scale=out_color_matrix=bt709:out_range=tv,format=yuv444p,\
                     setparams=range=tv:color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709,\
                     zscale=t=linear:npl=203,format=gbrpf32le,\
                     zscale=p=2020:t={transfer}:m=2020_ncl:r=tv:npl=203,format=yuv420p10le"
                );
                let mut args = vec!["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "256x64"];
                args.extend(["-r", "30", "-i", "pipe:0", "-vf", &filter, "-c:v", "libx265"]);
                args.extend(["-x265-params", "log-level=error:crf=8", "-tag:v", "hvc1"]);
                args.extend(["-color_primaries", "bt2020", "-color_trc", transfer]);
                args.extend(["-colorspace", "bt2020nc", path.to_str().unwrap()]);
                ffmpeg(&args, &rgb);

                let mut media = open(tools, &path);
                let video = media.video.clone().unwrap();
                assert!(video.hdr && video.tone_mapped);
                let error = |media: &MediaFile| {
                    let cancel = CancelToken::new();
                    let mut source = FrameSource::open(tools, media, 5..6, FULL, &cancel).unwrap();
                    let mut rgba = Vec::new();
                    assert!(source.read(&mut rgba).unwrap());
                    let mut largest = 0;
                    for (index, color) in COLORS.iter().enumerate() {
                        let at = (32 * 256 + index * 64 + 32) * 4;
                        for (value, wanted) in rgba[at..].iter().zip(color) {
                            largest = largest.max(value.abs_diff(*wanted));
                        }
                    }
                    largest
                };
                let mapped = error(&media);
                assert!(mapped < 20, "{transfer}: {mapped}");
                let cancel = CancelToken::new();
                let source = ProxySource::Media(&media);
                let mut proxy =
                    Proxy::create(tools, source, folder, &cancel, &mut |_, _| {}).unwrap();
                let mut rgba = Vec::new();
                proxy.read_frame(5, &mut rgba).unwrap();
                let red = (32 * 256 + 32) * 4;
                for (value, wanted) in rgba[red..].iter().zip(COLORS[0]) {
                    assert!(value.abs_diff(wanted) < 24, "{transfer}: {value} {wanted}");
                }
                // What an FFmpeg without the filters gives: pale, but it works.
                media.video.as_mut().unwrap().tone_mapped = false;
                let pale = error(&media);
                assert!(pale > 40, "{transfer}: {pale}");
            });
        }
    });
}

#[test]
fn picture_and_sound_stay_together() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("eszaman");
    const COUNT: usize = 300;
    const AT: usize = 131;
    let encode = format!("{X264} -c:a aac -b:a 128k");
    // How the streams are moved, and by how many frames the sound comes later.
    let cases = [
        ("birlikte.mp4", [0.0, 0.0], 0),
        ("ses-gec.mp4", [0.0, 0.7], 42),
        ("ses-gec.mkv", [0.0, 0.7], 42),
        ("ses-gec.ts", [0.0, 0.7], 42),
        ("ses-erken.mp4", [0.5, 0.0], -30),
        ("ses-erken.mkv", [0.5, 0.0], -30),
    ];
    thread::scope(|scope| {
        for (name, inputs, later) in cases {
            let (tools, folder, encode) = (&tools, &folder, &encode);
            scope.spawn(move || {
                let path = folder.join(name);
                flash_and_beep(&path, COUNT, AT, inputs, encode);
                let media = open(tools, &path);
                assert!(media.has_sound);
                assert_eq!(media.frames, COUNT as u64, "{name}");
                let seen = numbers(tools, &media, 0..media.frames);
                assert_eq!(
                    seen.iter().position(|shown| *shown == FLASH),
                    Some(AT),
                    "{name}"
                );

                // All speeds once, and one from the middle for each way of storing the times.
                let speeds = match name {
                    "birlikte.mp4" => vec![(0, 100), (0, 50), (40, 200), (90, 25), (20, 400)],
                    _ => vec![(0, 100), (40, 50)],
                };
                let heard_at = (AT as i64 + later) as f64;
                for (from, speed) in speeds {
                    let frames = (media.frames - from) * 100 / u64::from(speed);
                    let sound = sound(tools, &media, from, frames, speed);
                    let heard = onset(&sound) as f64 / SAMPLES_PER_FRAME as f64;
                    let wanted = (heard_at - from as f64) * 100.0 / f64::from(speed);
                    let apart = heard - wanted;
                    // At a quarter of the speed one frame of the file is four of the result.
                    let allowed = if speed < 50 { 2.0 } else { 1.0 };
                    assert!(
                        apart.abs() <= allowed,
                        "{name} kare {from} hız {speed}: {apart} kare fark"
                    );
                }
            });
        }
    });
}

#[test]
fn sound_files_are_read_from_any_frame_without_a_seam() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("müzik");
    // Two tones that do not repeat within the file.
    let seconds = 20;
    let samples: Vec<Frame> = (0..48_000 * seconds)
        .map(|n| {
            let t = n as f32 / 48_000.0;
            [t * (200.0 + 20.0 * t), t * (300.0 + 15.0 * t)]
                .map(|turns| (turns.fract() * std::f32::consts::TAU).sin() * 0.4)
        })
        .collect();
    let raw = folder.join("ses.f32");
    write_sound(&raw, &samples);
    let raw = raw.to_str().unwrap();
    let cover = folder.join("kapak.png");
    let cover = cover.to_str().unwrap();
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=300x300",
            "-frames:v",
            "1",
            cover,
        ],
        &[],
    );
    let input = ["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", raw];
    thread::scope(|scope| {
        for (name, encode) in [
            ("a.wav", "-c:a pcm_s16le"),
            ("a.flac", "-c:a flac"),
            ("a.mp3", "-q:a 4"),
            ("a.m4a", "-c:a aac -b:a 160k"),
            ("a.ogg", "-c:a libvorbis"),
            ("44100.mp3", "-ar 44100 -b:a 128k"),
            (
                "kapakli.mp3",
                "-map 0 -map 1 -c:v copy -disposition:v attached_pic -b:a 192k",
            ),
            (
                "kapakli.m4a",
                "-map 0 -map 1 -c:v copy -disposition:v attached_pic -c:a aac",
            ),
        ] {
            let (tools, folder, input, samples) = (&tools, &folder, &input, &samples);
            scope.spawn(move || {
                let path = folder.join(name);
                let mut args = input.to_vec();
                if encode.contains("-map 1") {
                    args.extend(["-i", cover]);
                }
                args.extend(encode.split_whitespace());
                args.push(path.to_str().unwrap());
                ffmpeg(&args, &[]);

                let media = open(tools, &path);
                assert!(media.video.is_none() && media.has_sound, "{name}");
                let length = 60 * seconds as u64;
                assert!(
                    (length..length + 6).contains(&media.frames),
                    "{name} {}",
                    media.frames
                );
                let all = sound(tools, &media, 0, length, 100);
                let distance = |a: &[Frame], b: &[Frame]| {
                    let pairs = a.as_flattened().iter().zip(b.as_flattened());
                    pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
                };
                if name == "a.wav" {
                    assert!(distance(&all, samples) < 0.001);
                }
                for from in [333, 1111] {
                    let part = sound(tools, &media, from, 60, 100);
                    let start = from as usize * SAMPLES_PER_FRAME;
                    let apart = distance(&part, &all[start..start + part.len()]);
                    assert!(apart < 0.02, "{name} kare {from}: {apart}");
                }
                // The end of the file is followed by silence.
                let end = sound(tools, &media, length - 1, 600, 100);
                assert!(end[SAMPLES_PER_FRAME * 10..].iter().all(|s| *s == [0.0; 2]));
            });
        }
    });
}

#[test]
fn mono_sound_keeps_its_level_and_pitch() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("mono");
    let path = folder.join("mono.wav");
    let tone = "sine=f=1000:r=44100:d=4,volume=4,aformat=channel_layouts=mono";
    ffmpeg(&["-f", "lavfi", "-i", tone, path.to_str().unwrap()], &[]);
    let media = open(&tools, &path);
    for speed in [25, 100, 400] {
        let sound = sound(&tools, &media, 0, 48, speed);
        let middle = &sound[9600..33_600];
        let peak = middle.iter().map(|s| s[0]).fold(0.0, f32::max);
        // `sine` has an amplitude of 1/8.
        assert!((peak - 0.5).abs() < 0.03, "{speed}: {peak}");
        assert!(middle.iter().all(|[left, right]| left == right));
        let turns = middle
            .windows(2)
            .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0);
        let turns = turns.count() as i64;
        assert!((turns - 500).abs() <= 5, "{speed}: {turns}");
    }
    for speed in [24, 401] {
        let result = SoundSource::open(&tools, &media, 0, 1, speed, &CancelToken::new());
        assert!(matches!(result, Err(ExportError::Speed(_))));
    }
}

#[test]
fn unusable_files_say_why() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("bozuk");
    let path = |name: &str| folder.join(name);
    let error = |name: &str| {
        let error = inspect(&tools, &path(name), &CancelToken::new()).unwrap_err();
        assert!(error.to_string().contains(name), "{error}");
        error
    };
    fs::write(path("yazi.mp4"), "bu bir video değil").unwrap();
    fs::write(path("bos.mp4"), "").unwrap();
    fs::write(
        path("alt.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nmerhaba\n",
    )
    .unwrap();
    fs::create_dir(path("klasör")).unwrap();
    let picture = path("resim.png");
    let red = ["-f", "lavfi", "-i", "color=red", "-frames:v", "1"];
    ffmpeg(&[&red[..], &[picture.to_str().unwrap()]].concat(), &[]);
    video(
        &path("tam.mp4"),
        300,
        Timing::Fps(30, 1),
        &format!("{X264} -movflags +faststart"),
    );
    video(&path("tam.mkv"), 300, Timing::Fps(30, 1), X264);
    let whole = fs::read(path("tam.mp4")).unwrap();
    // Without faststart the description is at the end, so a cut file has none.
    video(&path("son.mp4"), 30, Timing::Fps(30, 1), X264);
    let end = fs::read(path("son.mp4")).unwrap();
    fs::write(path("kesik.mp4"), &end[..end.len() / 2]).unwrap();

    let missing = error("yok.mp4");
    assert!(
        missing.to_string().starts_with("Dosya bulunamadı"),
        "{missing}"
    );
    for name in ["yazi.mp4", "bos.mp4", "kesik.mp4"] {
        assert!(
            matches!(error(name), ExportError::MediaUnsupported { .. }),
            "{name}"
        );
    }
    for name in ["alt.srt", "klasör", "resim.png"] {
        assert!(matches!(error(name), ExportError::MediaEmpty(_)), "{name}");
    }

    // A download that stopped is usable up to there.
    let mkv = fs::read(path("tam.mkv")).unwrap();
    fs::write(path("yarim.mkv"), &mkv[..mkv.len() / 2]).unwrap();
    let half = open(&tools, &path("yarim.mkv"));
    assert!((100..500).contains(&half.frames), "{}", half.frames);
    let seen = numbers(&tools, &half, 0..half.frames);
    assert_eq!(seen.len() as u64, half.frames);

    // The description is complete but the pictures of the second half are gone.
    let mut hollow = whole;
    let middle = hollow.len() / 2;
    hollow[middle..].fill(0);
    fs::write(path("oyuk.mp4"), hollow).unwrap();
    let media = open(&tools, &path("oyuk.mp4"));
    let cancel = CancelToken::new();
    let mut source = FrameSource::open(&tools, &media, 0..u64::MAX, FULL, &cancel).unwrap();
    let mut rgba = Vec::new();
    let end = loop {
        match source.read(&mut rgba) {
            Ok(true) => {}
            other => break other,
        }
    };
    assert!(
        matches!(end, Err(ExportError::MediaDamaged { .. })),
        "{end:?}"
    );

    // Another file under the same name.
    video(&path("tam.mp4"), 20, Timing::Fps(30, 1), X264);
    let mut old = open(&tools, &path("tam.mkv"));
    old.path = path("tam.mp4");
    let result = FrameSource::open(&tools, &old, 0..1, FULL, &cancel);
    assert!(matches!(result, Err(ExportError::MediaChanged(_))));
}

#[test]
fn a_change_of_size_in_the_middle_keeps_the_count() {
    let Some(tools) = tools() else { return };
    let folder = folder::folder("değişen");
    let (a, b) = (folder.join("a.ts"), folder.join("b.ts"));
    video(&a, 60, Timing::Fps(30, 1), X264);
    video(
        &b,
        60,
        Timing::Fps(30, 1),
        &format!("{X264} -vf scale=640:480 -output_ts_offset 2.066667"),
    );
    let joined = [fs::read(a).unwrap(), fs::read(b).unwrap()].concat();
    let path = folder.join("ab.ts");
    fs::write(&path, joined).unwrap();
    let media = open(&tools, &path);
    let seen = numbers(&tools, &media, 0..media.frames);
    let wanted: Vec<_> = (0..240).map(|frame| frame / 2 % 60).collect();
    assert_eq!(seen, wanted);
}

#[test]
fn a_slow_reader_is_not_a_hang_and_cancelling_is_prompt() {
    let Some(tools) = tools() else { return };
    // FFmpeg alone may need more than a second to start on a busy computer.
    let tools = tools.with_stall_limit(Duration::from_secs(4));
    let folder = folder::folder("iptal");
    let path = folder.join("uzun.mp4");
    let encode = format!("{X264} -vf scale=1280:960");
    video(&path, 300, Timing::Fps(30, 1), &encode);
    let media = open(&tools, &path);
    let cancel = CancelToken::new();
    let mut source = FrameSource::open(&tools, &media, 0..u64::MAX, FULL, &cancel).unwrap();
    let mut rgba = Vec::new();
    assert!(source.read(&mut rgba).unwrap());
    thread::sleep(Duration::from_millis(4500));
    assert!(source.read(&mut rgba).unwrap());

    let started = std::time::Instant::now();
    cancel.cancel();
    let end = loop {
        match source.read(&mut rgba) {
            Ok(true) => {}
            other => break other,
        }
    };
    assert!(matches!(end, Err(ExportError::Cancelled)), "{end:?}");
    // Usually at once. A busy computer needs longer, but a hang would take four seconds.
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(matches!(
        inspect(&tools, &path, &cancel),
        Err(ExportError::Cancelled)
    ));
}
