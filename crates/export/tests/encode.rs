//! End-to-end tests with the real FFmpeg. They are skipped with a message if it is missing.

mod support;

use std::fs;
use std::io::Write;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use sekans_export::{
    Encoder, ExportError, FfmpegFailure, FfmpegTools, Mp4Writer, probe, select_encoder, try_encoder,
};
use support::{FRAMES, SPEC, decode, draw, expected_mover_x, measure, write_wav};

/// Written past the test harness, which hides the output of passing tests.
fn skip(reason: &str) {
    let _ = writeln!(std::io::stderr(), "ATLANDI: {reason}");
}

fn tools() -> Option<FfmpegTools> {
    match FfmpegTools::from_path() {
        Ok(tools) => Some(tools),
        Err(ExportError::ToolNotFound(_)) => {
            skip("FFmpeg bulunamadı, bu test FFmpeg gerektirir");
            None
        }
        Err(other) => panic!("{other}"),
    }
}

/// A folder used by one test of one process, deleted at the end even if the test panics.
struct TestFolder(PathBuf);

impl Deref for TestFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            let message = format!("{} silinemedi: {error}", self.0.display());
            // A second panic would abort and hide the first one.
            if std::thread::panicking() {
                let _ = writeln!(std::io::stderr(), "{message}");
            } else {
                panic!("{message}");
            }
        }
    }
}

/// Creates an empty folder whose name has spaces and Turkish letters.
fn folder(test: &str) -> TestFolder {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("Çıktı ğüşıöç İ {test} {}-{id}", std::process::id());
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir(&path).unwrap();
    TestFolder(path)
}

#[test]
fn a_test_folder_is_deleted_after_a_panic() {
    let mut path = PathBuf::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let folder = folder("panik");
        path = folder.to_path_buf();
        fs::write(folder.join("dosya"), "x").unwrap();
        panic!("beklenen panik");
    }));
    assert!(result.is_err());
    assert!(path.is_absolute() && !path.exists());
}

fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn encodes_correctly(encoder: Encoder) {
    let Some(tools) = tools() else { return };
    if let Err(error) = try_encoder(&tools, encoder, SPEC) {
        // Only the hardware encoder may be missing on another machine.
        assert_eq!(encoder, Encoder::H264Amf, "{error}");
        skip(&format!("h264_amf bu makinede çalışmıyor: {error}"));
        return;
    }
    let folder = folder(encoder.name());
    let (wav, output) = (folder.join("ses dosyası.wav"), folder.join("ilk video.mp4"));
    write_wav(&wav, 2.0);

    let mut writer = Mp4Writer::start(&tools, encoder, SPEC, &wav, &output).unwrap();
    let mut frame = Vec::new();
    for index in 0..FRAMES {
        draw(index, &mut frame);
        writer.write_frame(&frame).unwrap();
    }
    let video = writer.finish().unwrap();

    assert_eq!(video.path, output);
    assert_eq!(files(&folder), ["ilk video.mp4", "ses dosyası.wav"]);
    let info = probe(&tools, &output).unwrap();
    assert_eq!(info, video.info);
    assert_eq!((info.width, info.height, info.fps), (1080, 1920, 60.0));
    assert_eq!((info.video_frames, info.video_duration), (120, 2.0));
    let audio = info.audio.unwrap();
    assert_eq!((audio.sample_rate, audio.channels), (48_000, 2));

    let decoded = decode(&output, |index, rgba| {
        let measured = measure(rgba);
        assert_eq!(measured.index, index, "kare sırası bozuk");
        assert!(measured.max_error() <= 6, "kare {index}: {measured:?}");
        let shift = measured.mover_x.abs_diff(expected_mover_x(index));
        assert!(shift <= 1, "kare {index}: {shift} piksel kayma");
    });
    assert_eq!(decoded, FRAMES);
}

#[test]
fn amf_produces_a_correct_video() {
    encodes_correctly(Encoder::H264Amf);
}

#[test]
fn x264_produces_a_correct_video() {
    encodes_correctly(Encoder::Libx264);
}

#[test]
fn a_working_encoder_is_selected() {
    let Some(tools) = tools() else { return };
    let choice = select_encoder(&tools, SPEC).unwrap();
    assert!(choice.to_string().contains(choice.encoder.name()));
}

#[test]
fn an_existing_file_is_not_replaced() {
    let Some(tools) = tools() else { return };
    let folder = folder("var olan");
    let (wav, output) = (folder.join("ses.wav"), folder.join("video.mp4"));
    write_wav(&wav, 0.1);
    fs::write(&output, "eski").unwrap();
    let error = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap_err();
    assert!(matches!(error, ExportError::OutputExists(_)), "{error}");
    assert_eq!(fs::read(&output).unwrap(), b"eski");
}

#[test]
fn dropping_the_writer_removes_the_partial_file() {
    let Some(tools) = tools() else { return };
    let folder = folder("iptal");
    let wav = folder.join("ses.wav");
    write_wav(&wav, 2.0);
    let output = folder.join("video.mp4");
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let mut frame = Vec::new();
    draw(0, &mut frame);
    for _ in 0..10 {
        writer.write_frame(&frame).unwrap();
    }
    // Ten frames exceed the pipe buffer, so FFmpeg has opened its output by now.
    assert!(folder.join("video.partial.mp4").exists());
    drop(writer);
    assert_eq!(files(&folder), ["ses.wav"]);
}

#[test]
fn an_ffmpeg_failure_is_explained_and_leaves_nothing() {
    let Some(tools) = tools() else { return };
    let folder = folder("hata");
    let (wav, output) = (folder.join("bozuk ses.wav"), folder.join("video.mp4"));
    fs::write(&wav, "bu bir ses dosyası değil").unwrap();
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let mut frame = Vec::new();
    draw(0, &mut frame);
    let error = (0..FRAMES)
        .find_map(|_| writer.write_frame(&frame).err())
        .expect("FFmpeg durduğu hâlde kareler kabul edildi");
    let expected = FfmpegFailure::Unexpected;
    assert!(matches!(error, ExportError::Ffmpeg { cause, .. } if cause == expected));
    assert_eq!(error.to_string(), "FFmpeg beklenmedik biçimde kapandı.");
    let detail = error.detail().unwrap();
    assert!(detail.contains("bozuk ses.wav"), "{detail}");
    drop(writer);
    assert_eq!(files(&folder), ["bozuk ses.wav"]);
}

#[test]
fn a_missing_audio_file_is_reported_before_anything_is_written() {
    let Some(tools) = tools() else { return };
    let folder = folder("ses yok");
    let (wav, output) = (folder.join("olmayan.wav"), folder.join("video.mp4"));
    let error = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap_err();
    assert!(matches!(error, ExportError::Audio { .. }), "{error}");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_partial_file_from_someone_else_is_kept() {
    let Some(tools) = tools() else { return };
    let folder = folder("yabancı");
    let (wav, output) = (folder.join("ses.wav"), folder.join("video.mp4"));
    let foreign = folder.join("video.partial.mp4");
    write_wav(&wav, 0.5);
    fs::write(&foreign, "başkasının").unwrap();

    let start = || Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let mut frame = Vec::new();
    draw(0, &mut frame);
    drop(start());
    assert_eq!(fs::read_to_string(&foreign).unwrap(), "başkasının");

    let mut writer = start();
    for _ in 0..30 {
        writer.write_frame(&frame).unwrap();
    }
    writer.finish().unwrap();
    assert_eq!(fs::read_to_string(&foreign).unwrap(), "başkasının");
    assert_eq!(
        files(&folder),
        ["ses.wav", "video.mp4", "video.partial.mp4"]
    );
}

#[test]
fn two_writers_for_the_same_output_do_not_share_a_file() {
    let Some(tools) = tools() else { return };
    let folder = folder("iki yazıcı");
    let (wav, output) = (folder.join("ses.wav"), folder.join("video.mp4"));
    write_wav(&wav, 0.5);
    let start = || Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let (mut first, mut second) = (start(), start());
    assert_eq!(
        files(&folder),
        ["ses.wav", "video.2.partial.mp4", "video.partial.mp4"]
    );

    let mut frame = Vec::new();
    draw(5, &mut frame);
    for _ in 0..30 {
        first.write_frame(&frame).unwrap();
        second.write_frame(&frame).unwrap();
    }
    first.finish().unwrap();
    let written = fs::read(&output).unwrap();
    let error = second.finish().unwrap_err();
    assert!(matches!(error, ExportError::OutputExists(_)), "{error}");
    assert_eq!(fs::read(&output).unwrap(), written);
    assert_eq!(files(&folder), ["ses.wav", "video.mp4"]);
}

#[cfg(windows)]
#[test]
fn a_folder_without_write_permission_is_explained() {
    let Some(tools) = tools() else { return };
    let folder = folder("izin");
    let wav = folder.join("ses.wav");
    write_wav(&wav, 0.1);
    let locked = folder.join("kilitli klasör");
    fs::create_dir(&locked).unwrap();
    // S-1-1-0 is "Everyone" in every Windows language; WD forbids creating files.
    let status = std::process::Command::new("icacls")
        .arg(&locked)
        .args(["/deny", "*S-1-1-0:(WD)"])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    let output = locked.join("video.mp4");
    let error = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("yazma izni yok"), "{message}");
    assert!(error.detail().is_some());
}

#[test]
fn a_video_that_fails_verification_is_not_kept() {
    let Some(tools) = tools() else { return };
    let folder = folder("doğrulama");
    let (wav, output) = (folder.join("ses.wav"), folder.join("video.mp4"));
    // The audio is much longer than the ten frames of video.
    write_wav(&wav, 2.0);
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let mut frame = Vec::new();
    draw(0, &mut frame);
    for _ in 0..10 {
        writer.write_frame(&frame).unwrap();
    }
    let error = writer.finish().unwrap_err();
    assert!(error.to_string().contains("ses süresi"), "{error}");
    assert_eq!(files(&folder), ["ses.wav"]);
}

#[test]
fn a_frame_of_the_wrong_size_is_rejected() {
    let Some(tools) = tools() else { return };
    let folder = folder("boyut");
    let wav = folder.join("ses.wav");
    write_wav(&wav, 0.1);
    let output = folder.join("video.mp4");
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &wav, &output).unwrap();
    let error = writer.write_frame(&[0; 16]).unwrap_err();
    assert!(matches!(error, ExportError::FrameSize { .. }), "{error}");
}

#[test]
fn missing_ffmpeg_gives_a_turkish_message() {
    let error = FfmpegTools::new("olmayan-ffmpeg", "olmayan-ffprobe").unwrap_err();
    assert!(error.to_string().starts_with("FFmpeg bulunamadı"));
}
