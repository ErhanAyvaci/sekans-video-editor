//! End-to-end tests with the real FFmpeg. They are skipped with a message if it is missing.

mod support;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use fvs_export::{
    Encoder, ExportError, FfmpegTools, Mp4Writer, probe, select_encoder, try_encoder,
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

/// Creates an empty folder whose name has spaces and Turkish letters.
fn folder(test: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("Çıktı ğüşıöç İ {test}"));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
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
fn an_ffmpeg_failure_reports_the_cause_and_leaves_nothing() {
    let Some(tools) = tools() else { return };
    let folder = folder("hata");
    let missing = folder.join("olmayan ses.wav");
    let output = folder.join("video.mp4");
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, &missing, &output).unwrap();
    let mut frame = Vec::new();
    draw(0, &mut frame);
    let error = (0..FRAMES)
        .find_map(|_| writer.write_frame(&frame).err())
        .expect("FFmpeg durduğu hâlde kareler kabul edildi");
    assert!(error.to_string().contains("No such file"), "{error}");
    drop(writer);
    assert!(files(&folder).is_empty());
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
