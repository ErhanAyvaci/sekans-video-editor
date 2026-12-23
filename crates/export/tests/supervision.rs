//! Tests how the export treats an FFmpeg that is slow or stuck. The real one cannot be made to
//! hang on demand, so this program starts itself in the role of `ffmpeg` and `ffprobe`.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use sekans_export::media::{FrameSource, inspect};
use sekans_export::{
    CancelToken, Encoder, ExportError, ExportJob, FfmpegFailure, FfmpegTools, Mp4Writer,
    OutputDate, OutputFiles, VideoSpec, export_video, select_encoder,
};

const SPEC: VideoSpec = VideoSpec {
    width: 320,
    height: 240,
    fps: 60,
};
const FRAMES: usize = 5;
const STALL_LIMIT: Duration = Duration::from_millis(1500);
/// Far below the time the fake FFmpeg hangs, far above what stopping it needs.
const PROMPT: Duration = Duration::from_secs(6);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-version") => {}
        Some("-hide_banner") => fake_ffmpeg(&args),
        Some("-nostdin") => fake_reader(&args),
        Some("-v") if args.iter().any(|arg| arg.starts_with("compact")) => fake_listing(&args),
        Some("-v") => fake_ffprobe(),
        // Anything else comes from the test runner.
        _ => run_tests(),
    }
}

fn hang() -> ! {
    // Ends on its own in case the test fails to stop it.
    thread::sleep(Duration::from_secs(20));
    std::process::exit(1);
}

/// The mode name in the output path selects the behaviour.
fn fake_ffmpeg(args: &[String]) {
    if args.iter().any(|arg| arg == "lavfi") {
        if args.iter().any(|arg| arg == "h264_amf") {
            hang();
        }
        return;
    }
    let output = args.last().unwrap();
    let _open = open_exclusively(output);
    let mut stdin = std::io::stdin().lock();
    if output.contains("yazarken-donan") {
        hang();
    } else if output.contains("biterken-donan") {
        std::io::copy(&mut stdin, &mut std::io::sink()).unwrap();
        // A report without any news, as a stuck encoder would print it.
        for _ in 0..200 {
            println!("frame=5\ntotal_size=48\nprogress=continue");
            thread::sleep(Duration::from_millis(100));
        }
    } else if output.contains("yavas") {
        let mut chunk = vec![0; SPEC.frame_len() / 2];
        while stdin.read_exact(&mut chunk).is_ok() {
            thread::sleep(Duration::from_millis(250));
        }
        for frame in 1..=8 {
            println!("frame={frame}\nprogress=continue");
            thread::sleep(Duration::from_millis(300));
        }
    } else if output.contains("top-katlama") {
        // The disk fills up while a whole export is running.
        let mut start = vec![0; 20 * VideoSpec::SHORTS.frame_len()];
        stdin.read_exact(&mut start).unwrap();
        eprintln!("Error writing trailer: No space left on device");
        std::process::exit(1);
    } else {
        panic!("unknown role: {output}");
    }
}

/// While the fake runs, its output cannot be deleted. An empty folder proves that it is gone.
fn open_exclusively(path: &str) -> File {
    let mut options = File::options();
    options.write(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    options.open(path).unwrap()
}

fn fake_ffprobe() {
    let duration = FRAMES as f64 / f64::from(SPEC.fps);
    println!(
        "[STREAM]\ncodec_type=video\ncodec_name=h264\nwidth={}\nheight={}\navg_frame_rate={}/1\n\
         nb_frames={FRAMES}\nduration={duration}\ncolor_range=tv\ncolor_space=bt709\n\
         color_transfer=bt709\ncolor_primaries=bt709\n[/STREAM]\n[STREAM]\ncodec_type=audio\n\
         codec_name=aac\nsample_rate=48000\nchannels=2\nduration={duration}\n[/STREAM]",
        SPEC.width, SPEC.height, SPEC.fps
    );
}

/// Lists one stream, or its packets more slowly than the time limit allows without progress.
fn fake_listing(args: &[String]) {
    if args.iter().any(|arg| arg.starts_with("format")) {
        println!("stream|index=0|codec_name=h264|codec_type=video\nformat|format_name=mov,mp4");
        return;
    }
    for frame in 0..8 {
        println!(
            "pts_time={}|duration_time=0.1|flags=K__",
            frame as f64 / 10.0
        );
        thread::sleep(Duration::from_millis(300));
    }
}

/// Decodes the first picture. When all are asked for, it hangs after the first.
fn fake_reader(args: &[String]) {
    if args.iter().any(|arg| arg == "framecrc") {
        println!(
            "#tb 0: 1/1000000\n#dimensions 0: {}x{}",
            SPEC.width, SPEC.height
        );
        println!("0, 0, 0, 100000, 9, 0x0");
        return;
    }
    std::io::stdout()
        .write_all(&vec![7; SPEC.frame_len()])
        .unwrap();
    std::io::stdout().flush().unwrap();
    hang();
}

fn run_tests() {
    let tests: [(&str, fn()); 8] = [
        ("stall_while_writing", stall_while_writing),
        ("stall_while_finishing", stall_while_finishing),
        ("slow_is_not_stuck", slow_is_not_stuck),
        ("cancel_while_writing", cancel_while_writing),
        ("cancel_while_finishing", cancel_while_finishing),
        ("stuck_encoder_is_rejected", stuck_encoder_is_rejected),
        ("full_disk_ends_the_export", full_disk_ends_the_export),
        ("stall_while_reading", stall_while_reading),
    ];
    let failed = thread::scope(|scope| {
        let running = tests.map(|(name, test)| (name, scope.spawn(test)));
        running.map(|(name, test)| (name, test.join().is_err()))
    });
    for (name, failed) in failed {
        println!("test {name} ... {}", if failed { "FAILED" } else { "ok" });
    }
    if failed.iter().any(|(_, failed)| *failed) {
        std::process::exit(1);
    }
}

fn tools() -> FfmpegTools {
    let this = std::env::current_exe().unwrap();
    let tools = FfmpegTools::new(&this, &this).unwrap();
    tools.with_stall_limit(STALL_LIMIT)
}

struct Export {
    folder: PathBuf,
    writer: Mp4Writer,
    cancel: CancelToken,
}

const DATE: OutputDate = OutputDate {
    year: 2026,
    month: 12,
    day: 22,
};

fn folder(role: &str) -> PathBuf {
    let name = format!("Gözetim ğış {role} {}", std::process::id());
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn export(role: &str) -> Export {
    let folder = folder(role);
    let output = OutputFiles::reserve(&folder, role, DATE).unwrap();
    let cancel = CancelToken::new();
    let writer = Mp4Writer::start(&tools(), Encoder::Libx264, SPEC, output, &cancel).unwrap();
    Export {
        folder,
        writer,
        cancel,
    }
}

/// Fails unless the folder is empty. Deletes it.
fn assert_nothing_left(folder: &Path) {
    let left: Vec<_> = fs::read_dir(folder).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    fs::remove_dir(folder).unwrap();
}

fn write_frames(writer: &mut Mp4Writer) -> Result<(), ExportError> {
    let frame = vec![0; SPEC.frame_len()];
    (0..FRAMES).try_for_each(|_| writer.write_frame(&frame))
}

fn stall_while_writing() {
    let mut export = export("yazarken-donan");
    let started = Instant::now();
    let error = write_frames(&mut export.writer).unwrap_err();
    assert!(matches!(error, ExportError::Stalled { .. }), "{error}");
    assert!((STALL_LIMIT..PROMPT).contains(&started.elapsed()));
    drop(export.writer);
    assert_nothing_left(&export.folder);
}

fn stall_while_finishing() {
    let mut export = export("biterken-donan");
    write_frames(&mut export.writer).unwrap();
    let started = Instant::now();
    let error = export.writer.finish("{}", &[]).unwrap_err();
    assert!(matches!(error, ExportError::Stalled { .. }), "{error}");
    assert!((STALL_LIMIT..PROMPT).contains(&started.elapsed()));
    assert_nothing_left(&export.folder);
}

/// Takes in the frames and finishes them over longer than the limit, but never stands still.
fn slow_is_not_stuck() {
    let mut export = export("yavas");
    // FFmpeg is not to blame while the renderer is the slow one.
    thread::sleep(STALL_LIMIT + Duration::from_millis(500));
    let started = Instant::now();
    write_frames(&mut export.writer).unwrap();
    assert!(started.elapsed() > STALL_LIMIT);
    let started = Instant::now();
    let video = export.writer.finish("{}", &[]).unwrap();
    assert!(started.elapsed() > STALL_LIMIT);
    for path in [video.files.mp4, video.files.json, video.files.script] {
        fs::remove_file(path).unwrap();
    }
    assert_nothing_left(&export.folder);
}

fn cancel_later(cancel: &CancelToken) -> thread::JoinHandle<Instant> {
    let cancel = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(400));
        cancel.cancel();
        Instant::now()
    })
}

fn cancel_while_writing() {
    let mut export = export("iptal-yazarken-donan");
    let cancelled = cancel_later(&export.cancel);
    let error = write_frames(&mut export.writer).unwrap_err();
    assert!(matches!(error, ExportError::Cancelled), "{error}");
    // Less than the stall limit, so it was not the time limit that ended the call.
    assert!(cancelled.join().unwrap().elapsed() < STALL_LIMIT / 2);
    drop(export.writer);
    assert_nothing_left(&export.folder);
}

fn cancel_while_finishing() {
    let mut export = export("iptal-biterken-donan");
    write_frames(&mut export.writer).unwrap();
    let cancelled = cancel_later(&export.cancel);
    let error = export.writer.finish("{}", &[]).unwrap_err();
    assert!(matches!(error, ExportError::Cancelled), "{error}");
    assert!(cancelled.join().unwrap().elapsed() < STALL_LIMIT / 2);
    assert_nothing_left(&export.folder);
}

fn stuck_encoder_is_rejected() {
    let choice = select_encoder(&tools(), SPEC, &CancelToken::new()).unwrap();
    assert_eq!(choice.encoder, Encoder::Libx264);
    assert_eq!(choice.rejected.len(), 1);
    assert_eq!(choice.rejected[0].encoder, Encoder::H264Amf);
}

/// The writer fails on its own thread while the frames are still being drawn.
fn full_disk_ends_the_export() {
    let folder = folder("disk dolu");
    let job = ExportJob {
        config: &Default::default(),
        folder: &folder,
        date: DATE,
    };
    let error = export_video(&tools(), job, &CancelToken::new(), &mut |_| {}).unwrap_err();
    if let ExportError::Render(error) = error {
        eprintln!("ATLANDI: ekran kartı gerekli: {error}");
    } else {
        let cause = FfmpegFailure::DiskFull;
        assert!(
            matches!(&error, ExportError::Ffmpeg { cause: c, .. } if *c == cause),
            "{error}"
        );
    }
    assert_nothing_left(&folder);
}

fn stall_while_reading() {
    let folder = folder("okuma");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("video.mp4");
    fs::write(&file, "x").unwrap();
    let cancel = CancelToken::new();
    let started = Instant::now();
    let media = inspect(&tools(), &file, &cancel).unwrap();
    assert!(started.elapsed() > STALL_LIMIT);
    assert_eq!(media.frames, 48);

    let size = (SPEC.width, SPEC.height);
    let mut source = FrameSource::open(&tools(), &media, 0..48, size, &cancel).unwrap();
    let mut rgba = Vec::new();
    assert!(source.read(&mut rgba).unwrap());
    assert_eq!(rgba, vec![7; SPEC.frame_len()]);
    // A caller that takes its time is not FFmpeg's fault.
    thread::sleep(STALL_LIMIT + Duration::from_millis(500));
    let started = Instant::now();
    let error = source.read(&mut rgba).unwrap_err();
    assert!(matches!(error, ExportError::Stalled { .. }), "{error}");
    // The time counts from the last look of the watcher, shortly before the call.
    let least = STALL_LIMIT - Duration::from_millis(100);
    assert!((least..PROMPT).contains(&started.elapsed()));
    fs::remove_file(file).unwrap();
    assert_nothing_left(&folder);
}
