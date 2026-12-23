use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sekans_config::{APP_VERSION, ProjectConfig};

use super::MediaFile;
use super::inspect::Stamp;
use crate::ExportError;

/// Changes whenever the same source would give a different proxy file.
const FORMAT: u32 = 1;
const PREFIX: &str = "proxy-";
const ENDING: &str = ".sekproxy";
const PARTIAL_ENDING: &str = ".partial.sekproxy";

/// What a [`Proxy`](super::Proxy) is made from.
#[derive(Debug, Clone, Copy)]
pub enum ProxySource<'a> {
    /// A video or sound file.
    Media(&'a MediaFile),
    /// The video that [`export_video`](crate::export_video) makes from these settings.
    Simulation(&'a ProjectConfig),
}

impl ProxySource<'_> {
    /// Text that is different for every source. Stored in the file, so that a proxy of another
    /// source is never taken for this one.
    pub(super) fn key(&self) -> Result<String, ExportError> {
        Ok(match self {
            Self::Media(media) => {
                let tone_mapped = media.video.as_ref().is_some_and(|video| video.tone_mapped);
                media_key(&media.path, &media.stamp, tone_mapped)
            }
            Self::Simulation(config) => {
                // As in the export: the picture depends on the running version.
                let config = ProjectConfig {
                    app_version: APP_VERSION.to_owned(),
                    ..(*config).clone()
                };
                let json = config.to_json().map_err(ExportError::Config)?;
                format!("{FORMAT}|simulation|{json}")
            }
        })
    }
}

/// The key of a file that need not have been inspected.
pub(super) fn media_key(path: &Path, stamp: &Stamp, tone_mapped: bool) -> String {
    format!(
        "{FORMAT}|media|{}|{}|{}|{tone_mapped}",
        path.display(),
        stamp.bytes,
        stamp.modified,
    )
}

pub(super) fn file_path(folder: &Path, key: &str) -> PathBuf {
    folder.join(format!("{PREFIX}{:016x}{ENDING}", hash(key)))
}

/// Name for a file that is still being written.
pub(super) fn partial_path(folder: &Path, key: &str, number: u32) -> PathBuf {
    let process = std::process::id();
    folder.join(format!(
        "{PREFIX}{:016x}-{process}-{number}{PARTIAL_ENDING}",
        hash(key)
    ))
}

/// FNV-1a. The names must stay the same with every version of the compiler.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Deletes proxies in `folder`, longest unused first, until they take up at most `max_bytes`.
/// Returns the size of what is left.
///
/// The files in `keep` stay in any case but count. Leftovers of a crashed app are deleted as well.
/// Only files that [`Proxy`](super::Proxy) has made are touched.
pub fn prune_proxies(folder: &Path, max_bytes: u64, keep: &[PathBuf]) -> Result<u64, ExportError> {
    /// A partial file that nobody has written to for this long is a leftover.
    const ABANDONED: Duration = Duration::from_secs(60 * 60);
    let failed = |source| ExportError::Proxy {
        path: folder.to_path_buf(),
        source,
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(failed(error)),
    };
    let mut proxies = Vec::new();
    let mut total = 0;
    for entry in entries {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        let kind = name.to_str().and_then(kind_of);
        // A file that vanishes in between is no longer of interest.
        let (Some(kind), Ok(data)) = (kind, entry.metadata()) else {
            continue;
        };
        let used = data.modified().map_err(failed)?;
        match kind {
            Kind::Partial => {
                let age = SystemTime::now().duration_since(used).unwrap_or_default();
                if age > ABANDONED {
                    let _ = fs::remove_file(entry.path());
                }
            }
            Kind::Complete => {
                total += data.len();
                if !keep.iter().any(|path| path.file_name() == Some(&name)) {
                    proxies.push((used, data.len(), entry.path()));
                }
            }
        }
    }
    proxies.sort();
    for (_, bytes, path) in proxies {
        if total <= max_bytes {
            break;
        }
        // One that cannot be deleted now gets its turn next time.
        if fs::remove_file(path).is_ok() {
            total -= bytes;
        }
    }
    Ok(total)
}

#[derive(Debug, PartialEq)]
enum Kind {
    Complete,
    Partial,
}

/// `None` for names that are not made here.
fn kind_of(name: &str) -> Option<Kind> {
    let name = name.strip_prefix(PREFIX)?;
    let is_hash = |text: &str| text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(name) = name.strip_suffix(PARTIAL_ENDING) {
        let mut parts = name.split('-');
        let own = is_hash(parts.next()?)
            && parts.clone().count() == 2
            && parts.all(|part| part.parse::<u32>().is_ok());
        return own.then_some(Kind::Partial);
    }
    is_hash(name.strip_suffix(ENDING)?).then_some(Kind::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_names_are_recognised() {
        let folder = Path::new("C:/ara");
        let name = |path: PathBuf| path.file_name().unwrap().to_str().unwrap().to_owned();
        assert_eq!(kind_of(&name(file_path(folder, "a"))), Some(Kind::Complete));
        assert_eq!(
            kind_of(&name(partial_path(folder, "a", 3))),
            Some(Kind::Partial)
        );
        for other in [
            "proxy-.sekproxy",
            "proxy-notes.sekproxy",
            "proxy-0123456789abcdef.txt",
            "proxy-0123456789abcdef-1.partial.sekproxy",
            "0123456789abcdef.sekproxy",
        ] {
            assert_eq!(kind_of(other), None, "{other}");
        }
    }

    #[test]
    fn simulations_differ_by_every_setting() {
        let mut config = ProjectConfig::default();
        let key = |config: &ProjectConfig| ProxySource::Simulation(config).key().unwrap();
        let first = key(&config);
        config.app_version = "eski".into();
        assert_eq!(key(&config), first);
        config.seed += 1;
        assert_ne!(key(&config), first);
    }
}
