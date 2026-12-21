//! Makes fatal errors visible: release builds have no console, so the message
//! is written to a text file and opened in Notepad.

use std::{env, fs, panic, process::Command};

const REPORT_FILE: &str = "fizik-video-studyosu-hata.txt";

/// Reports panics to the user in addition to the default stderr output.
pub fn install_panic_hook() {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        default_hook(info);
        show(&info.to_string());
    }));
}

/// Shows a fatal error to the user.
pub fn show(details: &str) {
    let text = report_text(details);
    eprintln!("{text}");

    let path = env::temp_dir().join(REPORT_FILE);
    let opened =
        fs::write(&path, &text).and_then(|()| Command::new("notepad.exe").arg(&path).spawn());
    if let Err(error) = opened {
        eprintln!("Hata raporu açılamadı: {error}");
    }
}

fn report_text(details: &str) -> String {
    format!(
        "Fizik Video Stüdyosu bir sorunla karşılaştı.\n\n\
         Uygulamayı kapatıp yeniden açmayı dene. Sorun sürerse bilgisayarı yeniden başlat \
         ve ekran kartı sürücüsünü güncelle.\n\n\
         Teknik ayrıntı (destek isterken bunu gönder):\n{details}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::report_text;

    #[test]
    fn report_keeps_technical_details() {
        assert!(report_text("adapter not found").contains("adapter not found"));
    }
}
