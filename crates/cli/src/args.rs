use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Kullanım: cli render [seçenekler]

Bir video üretir: MP4, aynı videoyu yeniden üreten JSON ve replik dosyası.

  --preset <dosya>   Ayarların okunacağı JSON dosyası (verilmezse varsayılan ayarlar)
  --seed <sayı>      Aynı ayar ve aynı sayı aynı videoyu verir (verilmezse rastgele;
                     JSON dosyasında yazan seed kullanılmaz, buraya yazılmalı)
  --out <klasör>     Çıktı klasörü (verilmezse Videolar\\Sekans)

Üretimi durdurmak için Ctrl+C.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Render(RenderArgs),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderArgs {
    pub preset: Option<PathBuf>,
    pub seed: Option<u64>,
    pub out: Option<PathBuf>,
}

/// Reads the arguments after the program name. The error is a Turkish message.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    match args.next() {
        None => return Ok(Command::Help),
        Some(name) if is_help(&name) => return Ok(Command::Help),
        Some(name) if name == "render" => {}
        Some(name) => return Err(format!("Bilinmeyen komut: {}", name.display())),
    }

    let mut render = RenderArgs::default();
    while let Some(option) = args.next() {
        if is_help(&option) {
            return Ok(Command::Help);
        }
        let mut value = || {
            args.next()
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("{} için bir değer yazılmamış.", option.display()))
        };
        let repeated = match option.to_str() {
            Some("--preset") => render.preset.replace(value()?.into()).is_some(),
            Some("--out") => render.out.replace(value()?.into()).is_some(),
            Some("--seed") => {
                let value = value()?;
                let seed = value.to_str().and_then(|text| text.parse().ok());
                let seed = seed.ok_or_else(|| {
                    format!(
                        "--seed 0 ile {} arasında bir tam sayı olmalı: {}",
                        u64::MAX,
                        value.display()
                    )
                })?;
                render.seed.replace(seed).is_some()
            }
            _ => return Err(format!("Bilinmeyen seçenek: {}", option.display())),
        };
        if repeated {
            return Err(format!("{} birden fazla kez yazılmış.", option.display()));
        }
    }
    Ok(Command::Render(render))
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
    fn help_is_shown_on_request_and_without_a_command() {
        for args in [&[] as &[&str], &["--help"], &["render", "-h"]] {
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
        ] {
            let error = parse(args).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
    }
}
