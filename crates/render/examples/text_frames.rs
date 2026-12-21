//! Renders sample frames with texts and saves them as PNG files.
//!
//! `cargo run --release -p sekans-render --example text_frames [-- folder]`

#[path = "../tests/samples/mod.rs"]
mod samples;

use std::{error::Error, fs, path::PathBuf};

use sekans_config::{Look, TextConfig};
use sekans_render::{Effects, FrameRenderer, Gpu, SafeArea};
use sekans_sim::{FINALE_RESULT_AT, Finale, Outcome, Snapshot};

const DEFAULT_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../logs/T1.5/cikti");

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from(DEFAULT_FOLDER), PathBuf::from);
    fs::create_dir_all(&folder)?;

    let gpu = Gpu::headless()?;
    println!("Adapter: {}", gpu.description());
    let mut renderer = FrameRenderer::new(gpu.device, gpu.queue)?;

    let normal = TextConfig::default();
    let letters = TextConfig {
        title: "ğ ü ş ı ö ç İ Ğ Ü Ş Ö Ç".to_owned(),
        subtitle: "ğ ü ş ı ö ç İ Ğ Ü Ş Ö Ç: fişi fıstık, IĞDIR İĞNE".to_owned(),
        counter_label: "Işıklı İğne".to_owned(),
        goal_reached: "ğüşıöç İĞÜŞÖÇ".to_owned(),
        ..normal.clone()
    };
    // 60 characters each.
    let long = TextConfig {
        title: "Bu kadar uzun bir başlık çemberin üstüne acaba sığabilir mi?".to_owned(),
        subtitle: "Her çarpma yeni bir top ekler ve çember yavaş yavaş dolar ha".to_owned(),
        counter_label: "Çemberin içinde şu anda zıplayan bütün topların tam sayısı".to_owned(),
        goal_reached: "İNANILMAZ AMA GERÇEK: {sayı} TOPA TAM ZAMANINDA ULAŞILDI!!!".to_owned(),
        ..normal.clone()
    };
    let odd = TextConfig {
        title: "🎱 Emoji 👨‍👩‍👧 ve 漢字\nyeni satır".to_owned(),
        subtitle: "W".repeat(60),
        ..normal.clone()
    };

    let quiet = |snapshot| (snapshot, Effects::new(1));
    let result = |frames, outcome, count, radius| finale(frames, outcome, count, radius);
    let frames = [
        ("34-top", &normal, quiet(samples::arena(34, 18.0, 6))),
        ("1000-top", &normal, quiet(samples::arena(1000, 9.0, 6))),
        ("parlama", &normal, samples::burst(3, 1000, 9.0)),
        (
            "sonuc-hedef",
            &normal,
            result(60, Outcome::GoalReached, 1000, 9.0),
        ),
        (
            "sonuc-giris",
            &normal,
            result(32, Outcome::GoalReached, 1000, 9.0),
        ),
        (
            "sonuc-sure-bitti",
            &normal,
            result(45, Outcome::TimeUp, 742, 9.0),
        ),
        (
            "sonuc-40px-top",
            &normal,
            result(36, Outcome::GoalReached, 50, 40.0),
        ),
        (
            "harfler",
            &letters,
            result(60, Outcome::GoalReached, 0, 18.0),
        ),
        ("60-karakter", &long, quiet(samples::arena(34, 18.0, 6))),
        (
            "60-karakter-sonuc",
            &long,
            result(45, Outcome::GoalReached, 1000, 9.0),
        ),
        (
            "emoji-ve-tek-kelime",
            &odd,
            quiet(samples::arena(34, 18.0, 6)),
        ),
    ];
    let layer = SafeArea::STANDARD.layer();
    for look in Look::ALL {
        let look_name = format!("{look:?}").to_lowercase();
        for (name, texts, (snapshot, effects)) in &frames {
            renderer.set_texts(texts);
            renderer.render(snapshot, effects, look);
            let pixels = renderer.read_rgba()?;
            let path = folder.join(format!("{look_name}-{name}.png"));
            samples::save(&path, &pixels)?;
            println!("Saved: {}", path.display());
            if matches!(*name, "34-top" | "60-karakter") {
                let path = folder.join(format!("{look_name}-{name}-guvenli-alan.png"));
                samples::save(&path, &below(&pixels, &layer))?;
                println!("Saved: {}", path.display());
            }
        }
    }
    Ok(())
}

/// What the preview shows when it puts a layer on top of a frame.
fn below(frame: &[u8], layer: &[u8]) -> Vec<u8> {
    let blend = |(frame, layer): (&[u8], &[u8])| {
        let left = 255 - u32::from(layer[3]);
        [0, 1, 2, 3].map(|channel| {
            layer[channel].saturating_add((u32::from(frame[channel]) * left / 255) as u8)
        })
    };
    frame
        .chunks(4)
        .zip(layer.chunks(4))
        .flat_map(blend)
        .collect()
}

fn finale(frames: u32, outcome: Outcome, count: u32, radius: f32) -> (Snapshot, Effects) {
    let (mut snapshot, effects) = samples::burst(frames, count as usize, radius);
    snapshot.count = count;
    snapshot.goal = 1000;
    snapshot.finale = snapshot.finale.map(|finale| Finale {
        outcome,
        count,
        ..finale
    });
    let elapsed = snapshot.finale.map_or(0.0, |finale| finale.elapsed);
    assert!(elapsed >= FINALE_RESULT_AT);
    (snapshot, effects)
}
