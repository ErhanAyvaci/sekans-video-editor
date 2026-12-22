use std::io::{IsTerminal, Write};

use sekans_export::{Progress, Stage};

/// Prints how far the export has come: on one changing line in a terminal, and as a line per
/// stage and per tenth of the video in a file.
pub struct Report {
    terminal: bool,
    shown: Option<(Stage, u64)>,
}

impl Report {
    pub fn new() -> Self {
        Self {
            terminal: std::io::stdout().is_terminal(),
            shown: None,
        }
    }

    pub fn show(&mut self, progress: Progress) {
        let part = match (progress.stage, progress.total) {
            (Stage::Video, Some(total)) if total > 0 => {
                let percent = progress.frame * 100 / total;
                if self.terminal {
                    percent
                } else {
                    percent / 10 * 10
                }
            }
            _ => 0,
        };
        let now = (progress.stage, part);
        if self.shown == Some(now) {
            return;
        }
        // In a terminal a stage writes over its own line and leaves those of the others.
        let start = match self.shown {
            Some((stage, _)) if stage == progress.stage => "\r",
            Some(_) => "\n",
            None => "",
        };
        self.shown = Some(now);

        let line = match (progress.stage, progress.total) {
            (Stage::Video, Some(total)) => {
                let frame = progress.frame;
                format!("{}: %{part} ({frame}/{total} kare)", progress.stage)
            }
            _ => format!("{}...", progress.stage),
        };
        // A closed output is no reason to stop the export, so errors are ignored.
        let mut out = std::io::stdout().lock();
        let _ = if self.terminal {
            write!(out, "{start}{line}")
        } else {
            writeln!(out, "{line}")
        };
        let _ = out.flush();
    }

    /// Ends the changing line.
    pub fn end(&mut self) {
        if self.terminal && self.shown.is_some() {
            println!();
        }
    }
}
