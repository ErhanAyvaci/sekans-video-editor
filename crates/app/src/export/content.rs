//! What a video is made of.

use sekans_config::ProjectConfig;
use sekans_project::Project;

/// What the open screen would make a video of right now.
#[derive(Debug, Clone, Copy)]
pub enum Subject<'a> {
    Game(&'a ProjectConfig),
    Project(&'a Project),
}

/// A copy for one video. What the user changes later does not get into it.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Game(Box<ProjectConfig>),
    Project(Box<Project>),
}

impl From<Subject<'_>> for Content {
    fn from(subject: Subject) -> Self {
        match subject {
            Subject::Game(config) => Self::Game(Box::new(config.clone())),
            Subject::Project(project) => Self::Project(Box::new(project.clone())),
        }
    }
}

impl Subject<'_> {
    /// What the main button does.
    pub(super) fn help(self) -> &'static str {
        match self {
            Self::Game(_) => {
                "Şu anki ayarlarla ve bu şans numarasıyla sesli bir MP4 üretir; Videolar içindeki \
                 Sekans klasörüne koyar."
            }
            Self::Project(_) => {
                "Bu projedeki klipleri, yazıları ve sesleri birleştirip tek bir MP4 üretir; \
                 Videolar içindeki Sekans klasörüne koyar."
            }
        }
    }
}

impl Content {
    /// What the user may do while this video is made, on the screen that shows `now`.
    pub(super) fn note(&self, now: Subject) -> &'static str {
        match (self, now) {
            (Self::Game(old), Subject::Game(new)) if **old == *new => {
                "Ayarları değiştirebilirsin; bu videoyu etkilemez."
            }
            (Self::Game(_), Subject::Game(_)) => {
                "Değiştirdiğin ayarlar bu videoya girmez, sonraki videoda geçerli olur."
            }
            (Self::Project(old), Subject::Project(new)) if **old == *new => {
                "Düzenlemeye devam edebilirsin; bu videoyu etkilemez."
            }
            // Also right when another project was opened.
            (Self::Project(_), Subject::Project(_)) => {
                "Video, “Video üret”e bastığın andaki hâliyle üretiliyor; sonraki düzenlemeler \
                 girmez."
            }
            (Self::Game(_), Subject::Project(_)) => {
                "“Üret” ekranındaki oyunun videosu. Düzenlemeye devam edebilirsin."
            }
            (Self::Project(_), Subject::Game(_)) => {
                "“Düzenle” ekranındaki projenin videosu. Ayarları değiştirebilirsin."
            }
        }
    }
}
