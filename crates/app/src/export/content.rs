//! What a video is made of.

use sekans_config::{Field, GameConfig, ProjectConfig};
use sekans_project::Project;

use crate::editor;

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
    /// What the list of videos calls it.
    pub(super) fn name(&self) -> String {
        match self {
            Self::Game(config) => {
                let game = match config.mode {
                    GameConfig::BallMultiplier(_) => Field::BallMultiplier.label(),
                };
                format!("{game}, şans numarası {}", config.seed)
            }
            Self::Project(project) => match project.name.trim() {
                "" => editor::NAMELESS.to_owned(),
                name => name.to_owned(),
            },
        }
    }

    /// Seconds of the video. `None` for a game: that turns out while it is played.
    pub(super) fn length(&self) -> Option<f64> {
        match self {
            Self::Game(_) => None,
            Self::Project(project) => {
                Some(project.duration() as f64 / f64::from(sekans_sim::FRAMES_PER_SECOND))
            }
        }
    }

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
