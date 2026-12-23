use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use sekans_sim::Outcome;
use sekans_sim::hunt::{Found, GameSummary, HuntReport, hunt};

use crate::args::HuntArgs;

/// Plays the seeds and prints the best ones. The error is a Turkish message.
pub fn run(args: HuntArgs) -> Result<(), String> {
    let preset = args.preset.as_deref();
    let config = crate::read_config(preset)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let on_ctrl_c = Arc::clone(&cancel);
    ctrlc::set_handler(move || on_ctrl_c.store(true, Ordering::Relaxed))
        .map_err(|error| format!("Ctrl+C dinlenemedi: {error}"))?;

    println!("Ayarlar: {}", crate::preset_name(preset));
    let started = Instant::now();
    let is_terminal = std::io::stdout().is_terminal();
    let report = hunt(&config, &args.request, &cancel, |report| {
        if is_terminal {
            let best = report.best.first().map_or(0.0, |found| found.score);
            let HuntReport { played, total, .. } = report;
            // A closed output is no reason to stop.
            let mut out = std::io::stdout().lock();
            let _ = write!(
                out,
                "\r{played}/{total} oyun, en yüksek puan {}   ",
                decimal(best)
            );
            let _ = out.flush();
        }
    })
    .map_err(|error| error.to_string())?;
    if is_terminal {
        println!();
    }

    let seconds = started.elapsed().as_secs_f64();
    if cancel.load(Ordering::Relaxed) {
        println!("Durduruldu. O ana kadar bulunanlar:");
    }
    println!(
        "{} oyun {} saniyede denendi (saniyede {}).",
        report.played,
        decimal(seconds),
        decimal(f64::from(report.played) / seconds.max(1e-3))
    );
    print!("{}", describe(&report, preset));
    Ok(())
}

/// The table and what goes with it.
fn describe(report: &HuntReport, preset: Option<&Path>) -> String {
    let mut text = String::new();
    let rejected = report.rejected;
    for (count, reason) in [
        (rejected.too_short, "çok kısa"),
        (rejected.too_long, "çok uzun"),
        (rejected.wrong_ending, "istenen sonla bitmiyor"),
        (rejected.failed, "hata verdi"),
    ] {
        if count > 0 {
            text += &format!("Elenen: {count} oyun {reason}.\n");
        }
    }
    let Some(best) = report.best.first() else {
        text += "\nİsteğine uyan oyun bulunamadı.\n";
        return text;
    };
    text += &format!(
        "\n{:>20}  {:>5}  {:>7}  {:<14}  Neden\n",
        "Seed", "Puan", "Süre", "Son"
    );
    for Found {
        score,
        game,
        reasons,
    } in &report.best
    {
        let reasons: Vec<_> = reasons.iter().map(ToString::to_string).collect();
        text += &format!(
            "{:>20}  {:>5}  {:>4} sn  {:<14}  {}\n",
            game.seed,
            decimal(*score),
            decimal(game.video_seconds),
            ending(game),
            reasons.join(", ")
        );
    }
    let preset = preset.map_or(String::new(), |path| {
        format!("--preset \"{}\" ", path.display())
    });
    text += &format!(
        "\nVideosunu üretmek için: cli render {preset}--seed {}\n",
        best.game.seed
    );
    text
}

fn ending(game: &GameSummary) -> String {
    match game.outcome {
        Outcome::GoalReached if game.bursts => "patlama".to_owned(),
        Outcome::GoalReached => "sakin".to_owned(),
        Outcome::TimeUp => format!("{}/{} top", game.most_balls, game.goal),
    }
}

fn decimal(value: f64) -> String {
    format!("{value:.1}").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use sekans_sim::hunt::{Reason, Rejected};

    use super::*;

    #[test]
    fn the_table_shows_the_results() {
        let game = GameSummary {
            seed: 42,
            video_seconds: 53.0,
            outcome: Outcome::TimeUp,
            goal_seconds: None,
            bursts: false,
            most_balls: 990,
            goal: 1000,
            seconds_left: 0.0,
            longest_pause: 1.0,
            growth: [0.1; 10],
        };
        let report = HuntReport {
            total: 2,
            played: 2,
            best: vec![Found {
                score: 71.26,
                game,
                reasons: vec![Reason::NearMiss { missing: 10 }, Reason::NoPauses],
            }],
            rejected: Rejected {
                too_long: 1,
                ..Rejected::default()
            },
        };
        let text = describe(&report, Some(Path::new("a b.json")));
        let row = "42   71,3  53,0 sn  990/1000 top    \
                   hedefi 10 topla kaçırıyor, hep yeni top geliyor\n";
        for part in [
            row,
            "Elenen: 1 oyun çok uzun.\n",
            "cli render --preset \"a b.json\" --seed 42\n",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!text.contains("çok kısa"));
        let nothing = describe(&HuntReport::default(), None);
        assert!(nothing.contains("bulunamadı"));
    }
}
