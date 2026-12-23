//! Headless entry point for testing and batch production.

mod args;
mod hunt;
mod report;

use std::fs;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use sekans_config::ProjectConfig;
use sekans_export::{
    CancelToken, ExportError, ExportJob, FfmpegTools, OutputDate, default_folder, export_video,
};

use args::{Command, RenderArgs};
use report::Report;

/// Wrong arguments, as opposed to a failed export.
const USAGE_ERROR: u8 = 2;
/// What shells expect of a program that was stopped with Ctrl+C.
const CANCELLED: u8 = 130;

fn main() -> ExitCode {
    let result = match args::parse(std::env::args_os().skip(1)) {
        Ok(Command::Help) => {
            println!("Sekans {}\n\n{}", sekans_config::APP_VERSION, args::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(Command::Render(args)) => render(args),
        Ok(Command::Hunt(args)) => hunt::run(args).map_err(Failure::Other),
        Err(message) => {
            eprintln!("Hata: {message}\n\n{}", args::HELP);
            return ExitCode::from(USAGE_ERROR);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Export(error @ ExportError::Cancelled)) => {
            eprintln!("{error} Yarım dosya bırakılmadı.");
            ExitCode::from(CANCELLED)
        }
        Err(Failure::Export(error)) => {
            eprintln!("Hata: {error}");
            if let Some(detail) = error.detail() {
                eprintln!("Ayrıntı: {detail}");
            }
            ExitCode::FAILURE
        }
        Err(Failure::Other(message)) => {
            eprintln!("Hata: {message}");
            ExitCode::FAILURE
        }
    }
}

enum Failure {
    Export(ExportError),
    /// Turkish message.
    Other(String),
}

impl From<ExportError> for Failure {
    fn from(error: ExportError) -> Self {
        Self::Export(error)
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}

fn render(args: RenderArgs) -> Result<(), Failure> {
    let started = Instant::now();
    let mut config = read_config(args.preset.as_deref())?;
    config.seed = args.seed.unwrap_or_else(random_seed);
    let folder = args.out.or_else(default_folder).ok_or_else(|| {
        "Videolar klasörü bulunamadı. Çıktı klasörünü --out ile yazın.".to_owned()
    })?;

    let cancel = CancelToken::new();
    let on_ctrl_c = cancel.clone();
    ctrlc::set_handler(move || on_ctrl_c.cancel())
        .map_err(|error| format!("Ctrl+C dinlenemedi: {error}"))?;

    println!("Ayarlar: {}", preset_name(args.preset.as_deref()));
    println!("Seed: {}", config.seed);

    let tools = FfmpegTools::from_path()?;
    let job = ExportJob {
        config: &config,
        folder: &folder,
        date: OutputDate::today(),
    };
    let mut report = Report::new();
    let export = export_video(&tools, job, &cancel, &mut |progress| report.show(progress));
    report.end();
    let export = export?;

    let video = &export.video;
    println!("Kodlayıcı: {}", export.encoder);
    println!(
        "Video: {:.1} saniye, {} kare. Üretim {:.1} saniye sürdü.",
        video.info.video_duration,
        video.frames,
        started.elapsed().as_secs_f64()
    );
    println!("MP4:      {}", video.files.mp4.display());
    println!("Ayarlar:  {}", video.files.json.display());
    println!("Replikler: {}", video.files.script.display());
    println!("\n{}", video.script.trim_end());
    Ok(())
}

fn read_config(preset: Option<&Path>) -> Result<ProjectConfig, String> {
    preset.map_or_else(|| Ok(ProjectConfig::default()), read_preset)
}

fn preset_name(preset: Option<&Path>) -> String {
    preset.map_or("varsayılan".to_owned(), |path| path.display().to_string())
}

fn read_preset(path: &Path) -> Result<ProjectConfig, String> {
    let explain = |reason: String| format!("{} kullanılamadı. {reason}", path.display());
    let bytes = fs::read(path).map_err(|error| explain(error.to_string()))?;
    let text =
        String::from_utf8(bytes).map_err(|_| explain("Dosya UTF-8 metin değil.".to_owned()))?;
    // Some editors put an invisible mark at the start of the file.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    ProjectConfig::from_json(text).map_err(|error| explain(error.to_string()))
}

/// Short enough to be written down.
fn random_seed() -> u64 {
    RandomState::new().hash_one("sekans") % 999_999_999 + 1
}
