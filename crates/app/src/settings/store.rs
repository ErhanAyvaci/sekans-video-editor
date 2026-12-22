//! Keeps the settings on disk.
//!
//! The settings file always holds the last settings that fit together. While the current ones do
//! not, they are kept next to it as a draft.

use std::{
    env, fs, io,
    io::Write as _,
    mem,
    path::{Path, PathBuf},
    process,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use sekans_config::{APP_VERSION, ConfigError, ProjectConfig};

use super::draft;

const SETTINGS_FILE: &str = "ayarlar.json";
const DRAFT_FILE: &str = "ayarlar-taslak.txt";
const MAX_BACKUPS: u32 = 999;

/// Folder of the settings, inside the user's application data.
pub fn user_folder() -> Option<PathBuf> {
    let data = env::var_os("APPDATA").filter(|path| !path.is_empty())?;
    Some(Path::new(&data).join("Sekans"))
}

/// Settings to start with.
#[derive(Debug, PartialEq)]
pub struct Loaded {
    pub config: ProjectConfig,
    /// Something the user should know.
    pub notice: Option<String>,
    /// Whether the settings may be written. Not when that would destroy a file that could neither
    /// be read nor put aside.
    pub writable: bool,
}

/// Reads the settings, or starts with `fresh` ones. Never fails and never deletes anything.
pub fn load(folder: &Path, fresh: ProjectConfig) -> Loaded {
    let path = folder.join(SETTINGS_FILE);
    let stored = match fs::read(&path) {
        Ok(bytes) => parse(&bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            return Loaded {
                config: fresh,
                notice: Some(format!(
                    "Ayar dosyası açılamadı ({}). Dosyaya dokunulmadı; varsayılan ayarlarla \
                     başlandı ve bu oturumdaki değişiklikler kaydedilmeyecek.",
                    explain(&error)
                )),
                writable: false,
            };
        }
    };

    let base = stored.as_ref().ok().cloned().flatten();
    let draft = fs::read_to_string(folder.join(DRAFT_FILE))
        .ok()
        .and_then(|text| draft::decode(&text, base.as_ref().unwrap_or(&fresh)));
    let start = match (&draft, &stored) {
        (Some(_), _) => "yarım kalan son değişikliklerle",
        _ => "varsayılan ayarlarla",
    };
    let (notice, writable) = match stored {
        Ok(_) => (None, true),
        Err(reason) => match put_aside(&path) {
            Ok(backup) => (
                Some(format!(
                    "{reason} Uygulama {start} başladı. Eski dosya silinmedi, “{backup}” adıyla \
                     saklandı."
                )),
                true,
            ),
            Err(error) => (
                Some(format!(
                    "{reason} Uygulama {start} başladı. Eski dosya yedeklenemedi ({}); ona \
                     dokunmamak için bu oturumdaki değişiklikler kaydedilmeyecek.",
                    explain(&error)
                )),
                false,
            ),
        },
    };

    let mut config = draft.or(base).unwrap_or(fresh);
    // These settings are for the next video, whatever version stored them.
    APP_VERSION.clone_into(&mut config.app_version);
    Loaded {
        config,
        notice,
        writable,
    }
}

/// The error is a Turkish sentence.
fn parse(bytes: &[u8]) -> Result<ProjectConfig, String> {
    let text = str::from_utf8(bytes).map_err(|_| "Ayar dosyası bozulmuş.".to_owned())?;
    // Notepad may put a byte order mark in front.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    ProjectConfig::from_json(text).map_err(|error| match error {
        ConfigError::NewerSchema { .. } => {
            "Ayar dosyası Sekans'ın daha yeni bir sürümüyle kaydedilmiş.".to_owned()
        }
        ConfigError::Invalid(_) => "Ayar dosyasında kullanılamayan değerler var.".to_owned(),
        _ => "Ayar dosyası bozulmuş.".to_owned(),
    })
}

/// Renames the file to a free backup name and returns that name.
fn put_aside(path: &Path) -> io::Result<String> {
    for number in 1..=MAX_BACKUPS {
        let name = format!("ayarlar-yedek-{number}.json");
        let backup = path.with_file_name(&name);
        if !backup.try_exists()? {
            fs::rename(path, backup)?;
            return Ok(name);
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn explain(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "izin yok veya dosya kullanımda".to_owned(),
        io::ErrorKind::StorageFull => "diskte yer yok".to_owned(),
        _ => error.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Saving,
    /// Reason in Turkish.
    Failed(String),
}

/// Writes settings on a thread of its own, once the user pauses.
pub struct Saver {
    /// `None` after [`finish`](Self::finish).
    configs: Option<Sender<ProjectConfig>>,
    results: Receiver<io::Result<()>>,
    thread: Option<JoinHandle<()>>,
    state: SaveState,
}

impl Saver {
    /// Waits until nothing changed for the time `pause`. `wake` is called after each writing.
    pub fn start(
        folder: PathBuf,
        pause: Duration,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (configs, incoming) = mpsc::channel();
        let (outgoing, results) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("settings".to_owned())
            .spawn(move || {
                let mut pending = Pending::default();
                while pending.collect(&incoming, pause) {
                    // Nobody listens any more when the application closes.
                    let _ = outgoing.send(pending.write(&folder));
                    wake();
                }
            })?;
        Ok(Self {
            configs: Some(configs),
            results,
            thread: Some(thread),
            state: SaveState::Saved,
        })
    }

    /// Returns at once.
    pub fn save(&mut self, config: &ProjectConfig) {
        if let Some(configs) = &self.configs
            && configs.send(config.clone()).is_ok()
        {
            self.state = SaveState::Saving;
        }
    }

    pub fn state(&mut self) -> &SaveState {
        while let Ok(result) = self.results.try_recv() {
            self.state = match result {
                Ok(()) => SaveState::Saved,
                Err(error) => SaveState::Failed(explain(&error)),
            };
        }
        &self.state
    }

    /// Writes what is left and waits for it.
    pub fn finish(&mut self) {
        self.configs = None;
        if let Some(thread) = self.thread.take() {
            // A panic over there has already been reported by the panic hook.
            let _ = thread.join();
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.finish();
    }
}

/// What the files should contain next.
#[derive(Default)]
struct Pending {
    valid: Option<ProjectConfig>,
    draft: Option<ProjectConfig>,
}

impl Pending {
    /// Waits for changes and then for a pause. `false` when there will be no more.
    fn collect(&mut self, incoming: &Receiver<ProjectConfig>, pause: Duration) -> bool {
        let Ok(first) = incoming.recv() else {
            return false;
        };
        self.add(first);
        // Someone who never pauses should not lose everything in a power cut.
        let deadline = Instant::now() + pause * 10;
        while Instant::now() < deadline {
            match incoming.recv_timeout(pause) {
                Ok(config) => self.add(config),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        true
    }

    fn add(&mut self, config: ProjectConfig) {
        if config.validate().is_ok() {
            self.valid = Some(config);
            self.draft = None;
        } else {
            self.draft = Some(config);
        }
    }

    /// Keeps what could not be written for the next attempt.
    fn write(&mut self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        if let Some(config) = &self.valid {
            let json = config.to_json().map_err(io::Error::other)?;
            write_whole(&folder.join(SETTINGS_FILE), &json)?;
        }
        let draft = folder.join(DRAFT_FILE);
        match &self.draft {
            Some(config) => write_whole(&draft, &draft::encode(config))?,
            None => match fs::remove_file(&draft) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            },
        }
        drop(mem::take(self));
        Ok(())
    }
}

/// Replaces the file in one step, so that it is never half written.
fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    // Two running copies of the application must not share this name.
    let temporary = path.with_extension(format!("{}.tmp", process::id()));
    let result = write_synced(&temporary, text).and_then(|()| rename_patiently(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Virus scanners and backup programs hold files for a moment.
fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempts = 5;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && attempts > 0 => {
                attempts -= 1;
                thread::sleep(Duration::from_millis(40));
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::settings::{ball, ball_mut};

    const PAUSE: Duration = Duration::from_millis(30);

    /// A folder of its own for each test, never the one of the user.
    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("sekans-ayar-{}-{number}", process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
            fs::write(self.0.join(name), bytes).unwrap();
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }

        fn load(&self) -> Loaded {
            load(&self.0, fresh())
        }

        fn saver(&self) -> Saver {
            Saver::start(self.0.clone(), PAUSE, || {}).unwrap()
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fresh() -> ProjectConfig {
        ProjectConfig {
            seed: 4242,
            ..Default::default()
        }
    }

    fn changed(seed: u64) -> ProjectConfig {
        let mut config = fresh();
        config.seed = seed;
        config.texts.title = "Türkçe ğüşıöç İ".to_owned();
        ball_mut(&mut config).gravity = 712.3;
        config
    }

    /// Goal and ball size do not fit together.
    fn unfinished(seed: u64) -> ProjectConfig {
        let mut config = changed(seed);
        ball_mut(&mut config).ball_radius = 18.0;
        config
    }

    #[test]
    fn first_start_is_quiet_and_writes_nothing() {
        let folder = TestFolder::new();
        let loaded = load(&folder.0.join("yok"), fresh());
        assert_eq!((loaded.config, loaded.notice), (fresh(), None));
        assert!(loaded.writable);
        assert!(folder.names().is_empty());
    }

    #[test]
    fn saved_settings_come_back() {
        let folder = TestFolder::new();
        let nested = folder.0.join("yeni").join("Sekans");
        let mut saver = Saver::start(nested.clone(), PAUSE, || {}).unwrap();
        saver.save(&changed(1));
        saver.finish();
        assert_eq!(saver.state(), &SaveState::Saved);
        let loaded = load(&nested, fresh());
        assert_eq!((loaded.config, loaded.notice), (changed(1), None));
        assert_eq!(fs::read_dir(&nested).unwrap().count(), 1);
    }

    #[test]
    fn quick_changes_are_written_once() {
        let folder = TestFolder::new();
        let writings = std::sync::Arc::new(AtomicU32::new(0));
        let counter = writings.clone();
        let mut saver = Saver::start(folder.0.clone(), Duration::from_millis(400), move || {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        for seed in 1..=300 {
            saver.save(&changed(seed));
        }
        assert_eq!(saver.state(), &SaveState::Saving);
        saver.finish();
        assert_eq!(writings.load(Ordering::SeqCst), 1);
        assert_eq!(folder.load().config.seed, 300);
    }

    #[test]
    fn unfinished_settings_survive_next_to_the_last_valid_ones() {
        let folder = TestFolder::new();
        let mut saver = folder.saver();
        saver.save(&changed(1));
        saver.save(&unfinished(2));
        saver.finish();
        assert_eq!(folder.names(), [DRAFT_FILE, SETTINGS_FILE]);
        let kept = ProjectConfig::from_json(&folder.read(SETTINGS_FILE));
        assert_eq!(kept, Ok(changed(1)));
        assert_eq!(folder.load().config, unfinished(2));
        assert_eq!(folder.load().notice, None);

        let mut saver = folder.saver();
        saver.save(&changed(3));
        saver.finish();
        assert_eq!(folder.names(), [SETTINGS_FILE]);
        assert_eq!(folder.load().config, changed(3));
    }

    #[test]
    fn a_byte_order_mark_is_ignored() {
        let folder = TestFolder::new();
        let json = changed(5).to_json().unwrap();
        folder.write(SETTINGS_FILE, format!("\u{feff}{json}"));
        assert_eq!(folder.load().config, changed(5));
        assert_eq!(folder.load().notice, None);
    }

    #[test]
    fn unusable_files_are_put_aside_and_explained() {
        let newer = r#"{"schema_version": 3, "yeni": true}"#.as_bytes();
        let cases: [(&[u8], &str); 6] = [
            (b"{\"schema_version\": 1, \"se", "bozulmuş"),
            (b"", "bozulmuş"),
            (b"\xff\xfe\x00{", "bozulmuş"),
            (b"[1, 2]", "bozulmuş"),
            (newer, "daha yeni bir sürümüyle"),
            (
                br#"{"schema_version": 1, "sound": {"volume": 9}}"#,
                "kullanılamayan değerler",
            ),
        ];
        let folder = TestFolder::new();
        for (index, (bytes, reason)) in cases.into_iter().enumerate() {
            folder.write(SETTINGS_FILE, bytes);
            let loaded = folder.load();
            assert_eq!(loaded.config, fresh());
            assert!(loaded.writable);
            let backup = format!("ayarlar-yedek-{}.json", index + 1);
            let notice = loaded.notice.unwrap();
            for part in [reason, "varsayılan ayarlarla", "silinmedi", &backup] {
                assert!(notice.contains(part), "{notice}");
            }
            assert_eq!(fs::read(folder.0.join(&backup)).unwrap(), bytes);
            assert!(!folder.names().contains(&SETTINGS_FILE.to_owned()));
        }
        assert_eq!(folder.names().len(), 6);
    }

    #[test]
    fn a_damaged_file_does_not_cost_the_draft() {
        let folder = TestFolder::new();
        folder.write(SETTINGS_FILE, "{");
        folder.write(DRAFT_FILE, draft::encode(&unfinished(6)));
        let loaded = folder.load();
        assert_eq!(loaded.config, unfinished(6));
        assert!(loaded.notice.unwrap().contains("yarım kalan"));
        // A damaged draft is no reason to complain about good settings.
        folder.write(SETTINGS_FILE, changed(7).to_json().unwrap());
        folder.write(DRAFT_FILE, b"\xff");
        let loaded = folder.load();
        assert_eq!((loaded.config, loaded.notice), (changed(7), None));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let folder = TestFolder::new();
        // Reading a folder fails, as it does for a locked file.
        fs::create_dir(folder.0.join(SETTINGS_FILE)).unwrap();
        let loaded = folder.load();
        assert_eq!(loaded.config, fresh());
        assert!(!loaded.writable);
        assert!(loaded.notice.unwrap().contains("kaydedilmeyecek"));
        assert_eq!(folder.names(), [SETTINGS_FILE]);
    }

    #[test]
    fn a_failed_writing_is_reported_and_made_up_for() {
        let folder = TestFolder::new();
        let obstacle = folder.0.join(SETTINGS_FILE);
        fs::create_dir(&obstacle).unwrap();
        let mut saver = folder.saver();
        saver.save(&changed(8));
        let start = Instant::now();
        while saver.state() == &SaveState::Saving && start.elapsed().as_secs() < 20 {
            thread::sleep(PAUSE);
        }
        assert!(matches!(saver.state(), SaveState::Failed(_)));
        assert_eq!(folder.names(), [SETTINGS_FILE], "no temporary file is left");

        // The unfinished change alone would only write the draft.
        fs::remove_dir(&obstacle).unwrap();
        saver.save(&unfinished(9));
        saver.finish();
        assert_eq!(saver.state(), &SaveState::Saved);
        let kept = ProjectConfig::from_json(&folder.read(SETTINGS_FILE));
        assert_eq!(kept, Ok(changed(8)));
        assert_eq!(ball(&folder.load().config).ball_radius, 18.0);
    }

    #[test]
    fn settings_of_an_older_version_are_used_for_new_videos() {
        let folder = TestFolder::new();
        let mut old = changed(10);
        old.app_version = "0.0.1".to_owned();
        folder.write(SETTINGS_FILE, old.to_json().unwrap());
        assert_eq!(folder.load().config, changed(10));
    }
}
