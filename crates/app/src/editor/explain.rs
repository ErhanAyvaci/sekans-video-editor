//! Why a project did not become a video, with the names and places that the user sees.

use std::{io, path::Path};

use sekans_export::ExportError;
use sekans_project::{Project, SoundKind, Source};

use super::{
    time,
    timeline::{clip_name, file_name},
    workshop::about_file,
};

/// `None` when the usual message says it as well.
pub fn explain(project: &Project, error: &ExportError) -> Option<String> {
    if let ExportError::ShortGame { clip, end, frames } = error {
        return short_game(project, *clip, (*end).into(), *frames);
    }
    let (path, message) = about_file(error)?;
    let (place, thing) = place(project, path)?;
    let file = format!("“{}” ({place})", file_name(&path.to_string_lossy()));
    Some(match error {
        ExportError::MediaOpen { source, .. } if source.kind() == io::ErrorKind::NotFound => {
            format!(
                "{file} bulunamadı; taşınmış, silinmiş veya adı değişmiş olabilir. “Düzenle” \
                 ekranında “Dosyayı bul”a basıp yerini göster."
            )
        }
        ExportError::MediaChanged(_) => format!(
            "{file} projeye eklendikten sonra değişmiş. “Düzenle” ekranında {thing} silip \
             dosyayı yeniden ekle."
        ),
        _ => format!("{file}: {message}"),
    })
}

fn short_game(project: &Project, id: u64, end: u64, frames: u64) -> Option<String> {
    let mut clips = project.clips().iter().enumerate();
    let (index, clip) = clips.find(|(_, clip)| clip.id == id)?;
    let (end, last) = (time::format(end), time::format(frames));
    // It can only be shortened if something is left of it.
    let help = if u64::from(clip.start) < frames {
        format!(
            "“Düzenle” ekranında klibi seçip “Bitiş”i {last} yap ya da klibi silip oyunu yeniden \
             ekle."
        )
    } else {
        "“Düzenle” ekranında klibi silip oyunu yeniden ekle.".to_owned()
    };
    Some(format!(
        "{}. klip ({}) oyundan uzun: klip oyunun {end} anına kadar sürüyor, ama oyun artık \
         {last} anında bitiyor. {help}",
        index + 1,
        clip_name(clip),
    ))
}

/// Where a file is used first, and what has to be deleted there.
fn place(project: &Project, file: &Path) -> Option<(String, &'static str)> {
    let is_clip = |source: &Source| match source {
        Source::Video { path } => Path::new(path) == file,
        Source::Simulation(_) => false,
    };
    let mut clips = project.clips().iter();
    if let Some(index) = clips.position(|clip| is_clip(&clip.source)) {
        return Some((format!("{}. klip", index + 1), "klibi"));
    }
    let mut sounds = project.sounds().iter();
    let sound = sounds.find(|sound| Path::new(&sound.path) == file)?;
    let kind = match sound.kind {
        SoundKind::Music => "müzik",
        SoundKind::Voice => "konuşma",
    };
    Some((kind.to_owned(), "sesi"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{super::project_tests::with_files, *};

    #[test]
    fn a_clip_that_is_longer_than_its_game_is_named_with_its_place_and_times() {
        let mut project = with_files();
        let id = project.clips()[0].id;
        project.move_clip(id, 1).unwrap();
        let error = |frames| ExportError::ShortGame {
            clip: id,
            end: 400,
            frames,
        };
        assert_eq!(
            explain(&project, &error(350)).unwrap(),
            "2. klip (Top Katlama) oyundan uzun: klip oyunun 0:06,40 anına kadar sürüyor, ama \
             oyun artık 0:05,50 anında bitiyor. “Düzenle” ekranında klibi seçip “Bitiş”i 0:05,50 \
             yap ya da klibi silip oyunu yeniden ekle."
        );
        project.trim_clip(id, 380, 400).unwrap();
        let message = explain(&project, &error(350)).unwrap();
        assert!(!message.contains("Bitiş"), "{message}");
        assert!(message.ends_with("klibi silip oyunu yeniden ekle."));
    }

    #[test]
    fn files_are_named_with_their_places_and_what_helps() {
        let project = with_files();
        let path = |index: usize| match (&project.clips()[1].source, index) {
            (Source::Video { path }, 0) => PathBuf::from(path),
            _ => PathBuf::from(&project.sounds()[index - 1].path),
        };
        let open = |index, kind: io::ErrorKind| ExportError::MediaOpen {
            path: path(index),
            source: kind.into(),
        };
        for (error, message) in [
            (
                open(0, io::ErrorKind::NotFound),
                "“tatil.mp4” (2. klip) bulunamadı; taşınmış, silinmiş veya adı değişmiş olabilir. \
                 “Düzenle” ekranında “Dosyayı bul”a basıp yerini göster.",
            ),
            (
                open(1, io::ErrorKind::PermissionDenied),
                "“şarkı.mp3” (müzik): Dosya açılamadı: erişim izni yok.",
            ),
            (
                ExportError::MediaChanged(path(2)),
                "“giriş.wav” (konuşma) projeye eklendikten sonra değişmiş. “Düzenle” ekranında \
                 sesi silip dosyayı yeniden ekle.",
            ),
            (
                ExportError::MediaDamaged {
                    path: path(0),
                    seconds: 3.25,
                },
                "“tatil.mp4” (2. klip): Video dosyası bozuk, 3.2. saniyeden sonrası okunamıyor.",
            ),
        ] {
            assert_eq!(explain(&project, &error).as_deref(), Some(message));
        }
        // Not about the project.
        assert_eq!(explain(&project, &ExportError::NoEncoder(vec![])), None);
    }
}
