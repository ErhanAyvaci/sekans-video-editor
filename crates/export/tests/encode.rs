//! End-to-end tests with the real FFmpeg. They are skipped with a message if it is missing.

mod support;

use std::fs;
use std::io::Write;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sekans_export::{
    CancelToken, Encoder, ExportError, FfmpegFailure, FfmpegTools, Mp4Writer, OutputDate,
    OutputFiles, ScreenText, probe, select_encoder, try_encoder,
};
use support::{DATE, FRAMES, SPEC, decode, draw, expected_mover_x, measure, write_wav};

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

/// Reserves files for a test and writes their sound.
fn output(folder: &Path, seconds: f64) -> OutputFiles {
    let output = OutputFiles::reserve(folder, "top-katlama", DATE).unwrap();
    write_wav(output.wav_path(), seconds);
    output
}

fn start(tools: &FfmpegTools, output: OutputFiles) -> Mp4Writer {
    Mp4Writer::start(tools, Encoder::Libx264, SPEC, output, &CancelToken::new()).unwrap()
}

fn blank() -> Vec<u8> {
    let mut frame = Vec::new();
    draw(0, &mut frame);
    frame
}

fn write_blank(writer: &mut Mp4Writer, frames: usize) {
    let frame = blank();
    for _ in 0..frames {
        writer.write_frame(&frame).unwrap();
    }
}

fn encodes_correctly(encoder: Encoder) {
    let Some(tools) = tools() else { return };
    if let Err(error) = try_encoder(&tools, encoder, SPEC, &CancelToken::new()) {
        // Only the hardware encoder may be missing on another machine.
        assert_eq!(encoder, Encoder::H264Amf, "{error}");
        skip(&format!("h264_amf bu makinede çalışmıyor: {error}"));
        return;
    }
    let folder = folder(encoder.name());
    let output = output(&folder, 2.0);
    let texts = [ScreenText {
        text: "1000 topa ulaşabilir mi?".into(),
        start: 0.0,
        end: 1.5,
    }];

    let cancel = CancelToken::new();
    let mut writer = Mp4Writer::start(&tools, encoder, SPEC, output, &cancel).unwrap();
    let mut frame = Vec::new();
    for index in 0..FRAMES {
        draw(index, &mut frame);
        writer.write_frame(&frame).unwrap();
    }
    let video = writer.finish("{\"seed\": 7}", &texts).unwrap();

    let name = "top-katlama_2026-12-22_001";
    assert_eq!(video.files.mp4, folder.join(format!("{name}.mp4")));
    let expected = [".json", ".mp4", "_replikler.txt"].map(|ending| format!("{name}{ending}"));
    assert_eq!(files(&folder), expected);
    assert_eq!(
        fs::read_to_string(&video.files.json).unwrap(),
        "{\"seed\": 7}"
    );
    assert_eq!(
        fs::read_to_string(&video.files.script).unwrap(),
        video.script
    );
    assert_eq!(
        video.script,
        "Video süresi: 00:02.0\n\
         [00:00.0 - 00:01.5] (Ekran yazısı) 1000 topa ulaşabilir mi?\n\
         Konuşma: Yok\n"
    );
    let output = video.files.mp4;
    let info = probe(&tools, &output, &cancel).unwrap();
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
    let choice = select_encoder(&tools, SPEC, &CancelToken::new()).unwrap();
    assert!(choice.to_string().contains(choice.encoder.name()));
}

#[test]
fn a_file_that_appears_during_the_export_is_not_replaced() {
    let Some(tools) = tools() else { return };
    for ending in [".mp4", ".json", "_replikler.txt"] {
        let folder = folder("araya giren");
        let mut writer = start(&tools, output(&folder, 0.5));
        write_blank(&mut writer, 30);
        let foreign = folder.join(format!("top-katlama_2026-12-22_001{ending}"));
        fs::write(&foreign, "başkasının").unwrap();
        let error = writer.finish("{}", &[]).unwrap_err();
        assert!(matches!(&error, ExportError::OutputExists(path) if *path == foreign));
        assert_eq!(fs::read_to_string(&foreign).unwrap(), "başkasının");
        assert_eq!(files(&folder).len(), 1);
    }
}

#[test]
fn cancelling_from_another_thread_stops_ffmpeg_and_leaves_nothing() {
    let Some(tools) = tools() else { return };
    let folder = folder("iptal");
    let cancel = CancelToken::new();
    let output = output(&folder, 60.0);
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, output, &cancel).unwrap();
    write_blank(&mut writer, 10);
    // Ten frames exceed the pipe buffer, so FFmpeg has opened its output by now. It opens files
    // in a way that prevents deletion, so an empty folder also proves that FFmpeg is gone.
    let frame = blank();
    let (error, waited) = thread::scope(|scope| {
        let canceller = scope.spawn(|| {
            thread::sleep(Duration::from_millis(200));
            cancel.cancel();
            Instant::now()
        });
        let error = (0..3600)
            .find_map(|_| writer.write_frame(&frame).err())
            .expect("iptal edildiği hâlde kareler kabul edildi");
        (error, canceller.join().unwrap().elapsed())
    });
    assert!(matches!(error, ExportError::Cancelled), "{error}");
    assert_eq!(error.to_string(), "Video üretimi iptal edildi.");
    assert!(waited < Duration::from_secs(3), "{waited:?}");
    let error = writer.finish("{}", &[]).unwrap_err();
    assert!(matches!(error, ExportError::Cancelled), "{error}");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_cancelled_export_is_not_published() {
    let Some(tools) = tools() else { return };
    let folder = folder("geç iptal");
    let cancel = CancelToken::new();
    let output = output(&folder, 0.5);
    let mut writer = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, output, &cancel).unwrap();
    write_blank(&mut writer, 30);
    cancel.cancel();
    let error = writer.finish("{}", &[]).unwrap_err();
    assert!(matches!(error, ExportError::Cancelled), "{error}");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_panic_leaves_nothing() {
    let Some(tools) = tools() else { return };
    let folder = folder("panikte");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut writer = start(&tools, output(&folder, 2.0));
        write_blank(&mut writer, 10);
        assert_eq!(files(&folder).len(), 2);
        panic!("beklenen panik");
    }));
    assert!(result.is_err());
    assert!(files(&folder).is_empty());
}

#[test]
fn an_ffmpeg_failure_is_explained_and_leaves_nothing() {
    let Some(tools) = tools() else { return };
    let folder = folder("hata");
    let output = output(&folder, 0.1);
    fs::write(output.wav_path(), "bu bir ses dosyası değil").unwrap();
    let mut writer = start(&tools, output);
    let frame = blank();
    let error = (0..FRAMES)
        .find_map(|_| writer.write_frame(&frame).err())
        .expect("FFmpeg durduğu hâlde kareler kabul edildi");
    let expected = FfmpegFailure::Unexpected;
    assert!(matches!(error, ExportError::Ffmpeg { cause, .. } if cause == expected));
    assert_eq!(error.to_string(), "FFmpeg beklenmedik biçimde kapandı.");
    let detail = error.detail().unwrap();
    assert!(detail.contains("_001.partial.wav"), "{detail}");
    assert!(writer.finish("{}", &[]).is_err());
    assert!(files(&folder).is_empty());
}

#[test]
fn a_missing_audio_file_is_reported() {
    let Some(tools) = tools() else { return };
    let folder = folder("ses yok");
    let output = output(&folder, 0.1);
    fs::remove_file(output.wav_path()).unwrap();
    let cancel = CancelToken::new();
    let error = Mp4Writer::start(&tools, Encoder::Libx264, SPEC, output, &cancel).unwrap_err();
    assert!(matches!(error, ExportError::Audio { .. }), "{error}");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_number_is_skipped_if_any_of_its_files_exists() {
    let folder = folder("dolu");
    let endings = [
        ".mp4",
        ".json",
        "_replikler.txt",
        ".partial.mp4",
        ".partial.wav",
    ];
    for (index, ending) in endings.iter().enumerate() {
        let name = format!("top-katlama_2026-12-22_{:03}{ending}", index + 1);
        fs::write(folder.join(name), "eski").unwrap();
    }
    let reserve = |mode, date| OutputFiles::reserve(&folder, mode, date).unwrap();
    let name = |output: &OutputFiles| {
        let path = output.wav_path().file_name().unwrap();
        path.to_str().unwrap().replace(".partial.wav", "")
    };
    let sixth = reserve("top-katlama", DATE);
    assert_eq!(name(&sixth), "top-katlama_2026-12-22_006");
    let seventh = reserve("top-katlama", DATE);
    assert_eq!(name(&seventh), "top-katlama_2026-12-22_007");
    let new_year = OutputDate {
        year: 2027,
        month: 1,
        day: 2,
    };
    let other_day = reserve("top-katlama", new_year);
    assert_eq!(name(&other_day), "top-katlama_2027-01-02_001");
    assert_eq!(name(&reserve("plinko", DATE)), "plinko_2026-12-22_001");

    drop((sixth, seventh, other_day));
    assert_eq!(files(&folder).len(), endings.len());
    for name in files(&folder) {
        assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), "eski");
    }
}

#[test]
fn exports_at_the_same_time_get_different_names() {
    let folder = folder("aynı anda");
    let reserved: Vec<OutputFiles> = thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    // Dropping every other one frees numbers while the others search.
                    let reserve = || OutputFiles::reserve(&folder, "top-katlama", DATE).unwrap();
                    (0..20)
                        .map(|index| (index, reserve()))
                        .filter(|(index, _)| index % 2 == 0)
                        .map(|(_, output)| output)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let threads = threads.into_iter();
        threads.flat_map(|item| item.join().unwrap()).collect()
    });
    assert_eq!(reserved.len(), 80);
    let mut paths: Vec<_> = reserved.iter().map(OutputFiles::wav_path).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), 80);
    assert_eq!(files(&folder).len(), 160);
    drop(reserved);
    assert!(files(&folder).is_empty());
}

#[cfg(windows)]
#[test]
fn a_folder_without_write_permission_is_explained() {
    let folder = folder("izin");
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

    let error = OutputFiles::reserve(&locked, "top-katlama", DATE).unwrap_err();
    let message = error.to_string();
    assert!(message.contains("yazma izni yok"), "{message}");
    assert!(error.detail().is_some());
}

#[test]
fn a_video_that_fails_verification_is_not_kept() {
    let Some(tools) = tools() else { return };
    let folder = folder("doğrulama");
    // The audio is much longer than the ten frames of video.
    let mut writer = start(&tools, output(&folder, 2.0));
    write_blank(&mut writer, 10);
    let error = writer.finish("{}", &[]).unwrap_err();
    assert!(error.to_string().contains("ses süresi"), "{error}");
    assert!(files(&folder).is_empty());
}

#[test]
fn a_frame_of_the_wrong_size_is_rejected() {
    let Some(tools) = tools() else { return };
    let folder = folder("boyut");
    let mut writer = start(&tools, output(&folder, 0.1));
    let error = writer.write_frame(&[0; 16]).unwrap_err();
    assert!(matches!(error, ExportError::FrameSize { .. }), "{error}");
}

#[test]
fn missing_ffmpeg_gives_a_turkish_message() {
    let error = FfmpegTools::new("olmayan-ffmpeg", "olmayan-ffprobe").unwrap_err();
    assert!(error.to_string().starts_with("FFmpeg bulunamadı"));
}
