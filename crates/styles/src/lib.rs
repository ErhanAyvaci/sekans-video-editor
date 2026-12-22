//! Styles of the arms in the circle.
//!
//! Every style is one file: its name, its settings, how it moves and what it looks like. To add one,
//! write the file and add its name to the list below; validation, simulation and drawing find
//! everything there. `README.md` shows how.
//!
//! This crate is pure and deterministic: the same settings and the same time always give the same
//! places. Units are those of `sekans-sim`: pixels of the 1080x1920 video with y growing downwards,
//! seconds and radians.

mod common;
mod config;
mod motion;
mod mouth;
mod setting;

pub use common::{BALL_RADIUS, CENTER, RADIUS};
pub use config::ArmConfig;
pub use motion::{Arm, Material, Motion, Part, Shape};
pub use mouth::{Mouth, MouthShape, Spot};
pub use setting::{Choice, Kind, Most, Setting, Situation, Style, Value, turkish};

/// Makes a module and an entry of [`ALL`] for each file.
macro_rules! styles {
    ($($file:ident,)*) => {
        $(mod $file;)*

        /// All styles, in the order in which they are offered. The first one is the default.
        pub static ALL: &[&Style] = &[$(&$file::STYLE),*];
    };
}

styles! {
    spin,
    opposed,
    scissors,
    press,
}

/// The style with this id.
pub fn find(id: &str) -> Option<&'static Style> {
    ALL.iter().copied().find(|style| style.id == id)
}

#[cfg(test)]
mod tests;
