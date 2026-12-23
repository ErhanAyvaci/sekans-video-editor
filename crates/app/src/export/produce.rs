//! The real work: settings or a project in, video in the user's video folder out.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use sekans_export::{
    CancelToken, ExportError, ExportJob, FfmpegTools, OutputDate, Progress, ProjectJob,
    default_folder, export_project, export_video,
};

use crate::{editor, trial};

use super::{
    content::Content,
    job::{Failure, Outcome, Problem, Video, Work, is_shared},
};

/// Finding FFmpeg takes a second, so it is only done once.
type Tools = Arc<Mutex<Option<FfmpegTools>>>;

/// Turns settings or a project into the work that produces the video.
pub fn producer() -> impl Fn(Content) -> Work {
    let tools = Tools::default();
    move |content| {
        let tools = tools.clone();
        Box::new(move |cancel, report| {
            let folder = trial::video_folder()
                .or_else(default_folder)
                .ok_or_else(|| {
                    Failure::Problem(Problem {
                        message: "Windows'un Videolar klasörü bulunamadı, bu yüzden video \
                                  kaydedilemiyor. Dosya Gezgini'nde Videolar'a sağ tıkla, \
                                  Özellikler'deki Konum sekmesinde var olan bir klasör seç ve \
                                  yeniden dene."
                            .to_owned(),
                        detail: None,
                        command: None,
                        is_shared: true,
                    })
                })?;
            produce(&content, &folder, &tools, cancel, report)
        })
    }
}

fn produce(
    content: &Content,
    folder: &Path,
    known: &Tools,
    cancel: &CancelToken,
    report: &mut (dyn FnMut(Progress) + Send),
) -> Outcome {
    let found = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = found().take();
    let tools = kept.map_or_else(FfmpegTools::from_path, Ok)?;
    if cancel.is_cancelled() {
        *found() = Some(tools);
        return Err(Failure::Cancelled);
    }
    let date = OutputDate::today();
    let result = match content {
        Content::Game(config) => {
            let job = ExportJob {
                config,
                folder,
                date,
            };
            export_video(&tools, job, cancel, report)
        }
        Content::Project(project) => {
            let job = ProjectJob {
                project,
                folder,
                date,
            };
            export_project(&tools, job, cancel, report)
        }
    };
    // After a problem it is looked for again: it may have been moved or removed.
    if matches!(result, Ok(_) | Err(ExportError::Cancelled)) {
        *found() = Some(tools);
    }
    let export = result.map_err(|error| failure(content, error))?;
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

/// Tells problems with a project in the words of the editor.
fn failure(content: &Content, error: ExportError) -> Failure {
    let message = match content {
        Content::Game(_) => None,
        Content::Project(project) => editor::explain(project, &error),
    };
    match message {
        Some(message) => Failure::Problem(Problem {
            message,
            detail: error.detail(),
            command: None,
            is_shared: is_shared(&error),
        }),
        None => error.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use sekans_export::Stage;
    use sekans_project::{Project, SoundKind, SoundLayer, Source, TextLayer};

    use super::*;
    use crate::{
        editor::live_tests::{BEEP, ffmpeg},
        settings::store::tests::TestFolder,
    };

    /// With FFmpeg and the graphics card: a video of half a second, a text and a song. Then the
    /// same without the song.
    #[test]
    fn a_project_with_files_becomes_a_video_or_names_what_is_missing() {
        let folder = TestFolder::new();
        let out = folder.0.join("videolar");
        let film = "-f lavfi -i testsrc=s=160x90:r=30:d=0.5 -c:v libx264 -preset ultrafast";
        let film = ffmpeg(&folder, "tatil.mp4", film);
        let song = ffmpeg(&folder, "şarkı.wav", BEEP);
        let mut project = Project::new("Dosyalı");
        let source = Source::Video { path: film };
        project.add_clip(0, source, 30).unwrap();
        project.add_text(TextLayer::new("Merhaba", 0, 20)).unwrap();
        let sound = SoundLayer::new(SoundKind::Music, song.clone(), 60, 0);
        project.add_sound(sound).unwrap();
        let content = Content::Project(Box::new(project));

        let tools = Tools::default();
        let mut stages = Vec::new();
        let mut make = || {
            let mut report = |progress: Progress| {
                if stages.last() != Some(&progress.stage) {
                    stages.push(progress.stage);
                }
            };
            produce(&content, &out, &tools, &CancelToken::new(), &mut report)
        };
        let video = make().unwrap();
        assert!((video.seconds - 0.5).abs() < 0.05, "{}", video.seconds);
        assert!(video.script.contains("Merhaba"), "{}", video.script);
        let name = video.mp4.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("duzenleme_") && video.mp4.starts_with(&out));
        let files = || fs::read_dir(&out).unwrap().count();
        let before = files();

        fs::remove_file(song).unwrap();
        let Err(Failure::Problem(problem)) = make() else {
            panic!("no problem");
        };
        let start = "“şarkı.wav” (müzik) bulunamadı;";
        assert!(problem.message.starts_with(start), "{}", problem.message);
        assert_eq!(files(), before);
        assert_eq!(stages, [Stage::Sound, Stage::Video, Stage::Finishing]);
    }
}
