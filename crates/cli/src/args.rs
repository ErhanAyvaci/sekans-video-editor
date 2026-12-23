use std::ffi::OsString;
use std::fmt::Display;
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::str::FromStr;

use sekans_sim::hunt::{Ending, HuntRequest};

pub const HELP: &str = "\
Kullanım: cli render [seçenekler]
          cli hunt [seçenekler]

render: Bir video üretir: MP4, aynı videoyu yeniden üreten JSON ve replik dosyası.

  --preset <dosya>   Ayarların okunacağı JSON dosyası (verilmezse varsayılan ayarlar)
  --seed <sayı>      Aynı ayar ve aynı sayı aynı videoyu verir (verilmezse rastgele;
                     JSON dosyasında yazan seed kullanılmaz, buraya yazılmalı)
  --out <klasör>     Çıktı klasörü (verilmezse Videolar\\Sekans)

hunt: Aynı ayarla birçok seed dener ve en heyecanlı oyunları puanıyla listeler.
      Video üretmez; beğendiğin seed'i render komutuna yaz.

  --preset <dosya>   Ayarların okunacağı JSON dosyası (verilmezse varsayılan ayarlar)
  --count <sayı>     Denenecek seed sayısı (verilmezse 200)
  --from <seed>      İlk seed (verilmezse 1)
  --min <saniye>     En kısa video süresi (verilmezse sınır yok)
  --max <saniye>     En uzun video süresi (verilmezse sınır yok)
  --ending <son>     burst: patlamayla biten, near-miss: hedefi kıl payı kaçıran,
                     any: fark etmez (verilmezse any)
  --top <sayı>       Listelenecek oyun sayısı (verilmezse 10)
  --threads <sayı>   Aynı anda oynanan oyun sayısı (verilmezse çekirdek sayısının bir eksiği)

Durdurmak için Ctrl+C. hunt o ana kadar bulduklarını yine listeler.";

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    Render(RenderArgs),
    Hunt(HuntArgs),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderArgs {
    pub preset: Option<PathBuf>,
    pub seed: Option<u64>,
    pub out: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HuntArgs {
    pub preset: Option<PathBuf>,
    pub request: HuntRequest,
}

/// Reads the arguments after the program name. The error is a Turkish message.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let name = match args.next() {
        None => return Ok(Command::Help),
        Some(name) if is_help(&name) => return Ok(Command::Help),
        Some(name) => name,
    };
    let known: &[&str] = match name.to_str() {
        Some("render") => &["--preset", "--seed", "--out"],
        Some("hunt") => &[
            "--preset",
            "--count",
            "--from",
            "--min",
            "--max",
            "--ending",
            "--top",
            "--threads",
        ],
        _ => return Err(format!("Bilinmeyen komut: {}", name.display())),
    };
    let Some(mut options) = Options::read(args, known)? else {
        return Ok(Command::Help);
    };
    let preset = options.take("--preset").map(PathBuf::from);
    if name == "render" {
        return Ok(Command::Render(RenderArgs {
            preset,
            seed: options.whole("--seed", 0..=u64::MAX)?,
            out: options.take("--out").map(PathBuf::from),
        }));
    }

    let default = HuntRequest::default();
    let counts = 1..=u32::MAX;
    let least = options.seconds("--min")?;
    let most = options.seconds("--max")?;
    let request = HuntRequest {
        first_seed: options
            .whole("--from", 0..=u64::MAX)?
            .unwrap_or(default.first_seed),
        count: options
            .whole("--count", counts.clone())?
            .unwrap_or(default.count),
        video_seconds: least.unwrap_or(*default.video_seconds.start())
            ..=most.unwrap_or(*default.video_seconds.end()),
        ending: options.ending("--ending")?.unwrap_or(default.ending),
        top: options
            .whole("--top", counts.clone())?
            .map_or(default.top, |top| top as usize),
        threads: options
            .whole("--threads", counts)?
            .and_then(|threads| NonZeroUsize::new(threads as usize)),
    };
    Ok(Command::Hunt(HuntArgs { preset, request }))
}

/// Options that were written, each with its value.
struct Options(Vec<(&'static str, OsString)>);

impl Options {
    /// `None` if one of them asks for help.
    fn read(
        mut args: impl Iterator<Item = OsString>,
        known: &[&'static str],
    ) -> Result<Option<Self>, String> {
        let mut options = Self(Vec::new());
        while let Some(option) = args.next() {
            if is_help(&option) {
                return Ok(None);
            }
            let Some(&name) = known.iter().find(|&&name| option == name) else {
                return Err(format!("Bilinmeyen seçenek: {}", option.display()));
            };
            let value = args
                .next()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("{name} için bir değer yazılmamış."))?;
            if options.0.iter().any(|(other, _)| *other == name) {
                return Err(format!("{name} birden fazla kez yazılmış."));
            }
            options.0.push((name, value));
        }
        Ok(Some(options))
    }

    fn take(&mut self, name: &str) -> Option<OsString> {
        let place = self.0.iter().position(|(other, _)| *other == name)?;
        Some(self.0.swap_remove(place).1)
    }

    /// Takes a value that `read` understands. The error says what it should have been.
    fn parse<T>(
        &mut self,
        name: &str,
        expected: impl FnOnce() -> String,
        read: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, String> {
        let Some(value) = self.take(name) else {
            return Ok(None);
        };
        match value.to_str().and_then(read) {
            Some(value) => Ok(Some(value)),
            None => Err(format!("{name} {} olmalı: {}", expected(), value.display())),
        }
    }

    fn whole<T: FromStr + PartialOrd + Display>(
        &mut self,
        name: &str,
        range: RangeInclusive<T>,
    ) -> Result<Option<T>, String> {
        self.parse(
            name,
            || {
                format!(
                    "{} ile {} arasında bir tam sayı",
                    range.start(),
                    range.end()
                )
            },
            |text| text.parse().ok().filter(|value| range.contains(value)),
        )
    }

    /// With a comma or a point.
    fn seconds(&mut self, name: &str) -> Result<Option<f64>, String> {
        self.parse(
            name,
            || "saniye olarak bir sayı".to_owned(),
            |text| {
                let value: f64 = text.replace(',', ".").parse().ok()?;
                (value.is_finite() && value >= 0.0).then_some(value)
            },
        )
    }

    fn ending(&mut self, name: &str) -> Result<Option<Ending>, String> {
        self.parse(
            name,
            || "burst, any veya near-miss".to_owned(),
            |text| match text {
                "burst" => Some(Ending::Burst),
                "any" => Some(Ending::Any),
                "near-miss" => Some(Ending::NearMiss),
                _ => None,
            },
        )
    }
}

fn is_help(arg: &OsString) -> bool {
    ["help", "--help", "-h", "/?"]
        .iter()
        .any(|help| arg == help)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        super::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn every_option_is_read() {
        let expected = RenderArgs {
            preset: Some("ayar dosyası.json".into()),
            seed: Some(u64::MAX),
            out: Some("Çıktı".into()),
        };
        let seed = u64::MAX.to_string();
        let args = ["render", "--out", "Çıktı", "--seed", &seed];
        let args = [args.as_slice(), &["--preset", "ayar dosyası.json"]].concat();
        assert_eq!(parse(&args), Ok(Command::Render(expected)));
        let nothing = Command::Render(RenderArgs::default());
        assert_eq!(parse(&["render"]), Ok(nothing));
    }

    #[test]
    fn every_option_of_a_hunt_is_read() {
        let args = "hunt --preset a.json --count 500 --from 7 --min 30 --max 42,5 \
                    --ending near-miss --top 3 --threads 2";
        let args: Vec<_> = args.split_whitespace().collect();
        let expected = HuntArgs {
            preset: Some("a.json".into()),
            request: HuntRequest {
                first_seed: 7,
                count: 500,
                video_seconds: 30.0..=42.5,
                ending: Ending::NearMiss,
                top: 3,
                threads: NonZeroUsize::new(2),
            },
        };
        assert_eq!(parse(&args), Ok(Command::Hunt(expected)));
        let nothing = Command::Hunt(HuntArgs::default());
        assert_eq!(parse(&["hunt"]), Ok(nothing));
    }

    #[test]
    fn help_is_shown_on_request_and_without_a_command() {
        for args in [
            &[] as &[&str],
            &["--help"],
            &["render", "-h"],
            &["hunt", "-h"],
        ] {
            assert_eq!(parse(args), Ok(Command::Help), "{args:?}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (args, message) in [
            (&["çiz"] as &[&str], "Bilinmeyen komut: çiz"),
            (&["render", "--sed", "3"], "Bilinmeyen seçenek: --sed"),
            (&["render", "--seed"], "--seed için bir değer yazılmamış."),
            (&["render", "--seed", "-1"], "--seed 0 ile"),
            (&["render", "--seed", "1,5"], "--seed 0 ile"),
            (&["render", "--seed", "1", "--seed", "2"], "birden fazla"),
            (&["render", "--top", "3"], "Bilinmeyen seçenek: --top"),
            (&["hunt", "--seed", "3"], "Bilinmeyen seçenek: --seed"),
            (&["hunt", "--count", "0"], "--count 1 ile"),
            (&["hunt", "--min", "kısa"], "--min saniye olarak"),
            (&["hunt", "--max", "inf"], "--max saniye olarak"),
            (&["hunt", "--ending", "son"], "burst, any veya near-miss"),
        ] {
            let error = parse(args).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
    }
}
