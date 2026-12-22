//! The real work: settings in, video in the user's video folder out.

use std::sync::{Arc, Mutex, PoisonError};

use sekans_config::ProjectConfig;
use sekans_export::{
    CancelToken, ExportError, ExportJob, FfmpegTools, OutputDate, Progress, default_folder,
    export_video,
};

use crate::trial;

use super::job::{Failure, Outcome, Problem, Video, Work};

/// Finding FFmpeg takes a second, so it is only done once.
type Tools = Arc<Mutex<Option<FfmpegTools>>>;

/// Turns settings into the work that produces their video.
pub fn producer() -> impl Fn(ProjectConfig) -> Work {
    let tools = Tools::default();
    move |config| {
        let tools = tools.clone();
        Box::new(move |cancel, report| produce(&config, &tools, cancel, report))
    }
}

fn produce(
    config: &ProjectConfig,
    known: &Tools,
    cancel: &CancelToken,
    report: &mut (dyn FnMut(Progress) + Send),
) -> Outcome {
    let folder = trial::video_folder()
        .or_else(default_folder)
        .ok_or_else(|| {
            Failure::Problem(Problem {
                message: "Windows'un Videolar klasörü bulunamadı, bu yüzden video kaydedilemiyor. \
                      Dosya Gezgini'nde Videolar'a sağ tıkla, Özellikler'deki Konum sekmesinde \
                      var olan bir klasör seç ve yeniden dene."
                    .to_owned(),
                detail: None,
                command: None,
            })
        })?;
    let found = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = found().take();
    let tools = kept.map_or_else(FfmpegTools::from_path, Ok)?;
    if cancel.is_cancelled() {
        *found() = Some(tools);
        return Err(Failure::Cancelled);
    }
    let job = ExportJob {
        config,
        folder: &folder,
        date: OutputDate::today(),
    };
    let result = export_video(&tools, job, cancel, report);
    // After a problem it is looked for again: it may have been moved or removed.
    if matches!(result, Ok(_) | Err(ExportError::Cancelled)) {
        *found() = Some(tools);
    }
    let export = result?;
    let note = (!export.encoder.rejected.is_empty()).then(|| {
        "Ekran kartının video kodlayıcısı çalışmadı; video işlemciyle kodlandı, bu daha uzun \
         sürer."
            .to_owned()
    });
    Ok(Video {
        mp4: export.video.files.mp4,
        seconds: export.video.info.video_duration,
        script: export.video.script,
        note,
    })
}
