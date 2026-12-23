//! The templates on disk. A template is a settings file under a name of its own.

use std::{
    ffi::OsString,
    fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
};

use sekans_config::{APP_VERSION, ProjectConfig};

use super::file_name;
use crate::settings::{
    old,
    store::{explain, write_whole},
};

/// Templates that come with the application: name and JSON.
const BUILT_IN: &[(&str, &str)] = &[
    (
        "Klasik 6 Kol",
        include_str!("../../../../presets/klasik-6-kol.json"),
    ),
    (
        "Hızlı Kaos",
        include_str!("../../../../presets/hizli-kaos.json"),
    ),
    (
        "Sakin Neon",
        include_str!("../../../../presets/sakin-neon.json"),
    ),
    ("Kolsuz", include_str!("../../../../presets/kolsuz.json")),
    (
        "1000 Top",
        include_str!("../../../../presets/1000-top.json"),
    ),
];

/// Settings need about one kilobyte.
const MAX_BYTES: u64 = 100_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub name: String,
    /// `None` for those that come with the application; they cannot be deleted.
    pub file: Option<OsString>,
    /// The settings, or why they cannot be used, in Turkish.
    pub content: Result<ProjectConfig, String>,
    /// What had to change in the settings of an older version, in Turkish.
    pub change: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Request {
    /// Reads the folder again.
    List,
    Save {
        name: String,
        config: Box<ProjectConfig>,
        overwrite: bool,
    },
    Delete(OsString),
}

/// Problems are in Turkish.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Listed(Vec<Template>, Option<String>),
    Saved(String),
    /// There is one with this name, and it was not overwritten.
    Taken,
    Deleted,
    Failed(String),
}

/// Works on the templates on a thread of its own.
pub struct Library {
    /// `None` after the end.
    requests: Option<Sender<Request>>,
    answers: Receiver<Answer>,
    thread: Option<JoinHandle<()>>,
}

impl Library {
    /// `folder` is made when it is needed. `wake` is called after every answer.
    pub fn start(folder: PathBuf, wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (requests, incoming) = mpsc::channel();
        let (outgoing, answers) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("templates".to_owned())
            .spawn(move || {
                for request in incoming {
                    let is_list = request == Request::List;
                    let mut replies = vec![answer(&folder, request)];
                    if !is_list {
                        replies.push(answer(&folder, Request::List));
                    }
                    for reply in replies {
                        // Nobody listens any more when the application closes.
                        let _ = outgoing.send(reply);
                    }
                    wake();
                }
            })?;
        Ok(Self {
            requests: Some(requests),
            answers,
            thread: Some(thread),
        })
    }

    /// Returns at once.
    pub fn ask(&self, request: Request) {
        if let Some(requests) = &self.requests {
            let _ = requests.send(request);
        }
    }

    pub fn answer(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

impl Drop for Library {
    /// Finishes what was asked for.
    fn drop(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            // A panic over there has already been reported by the panic hook.
            let _ = thread.join();
        }
    }
}

/// Why something with the folder went wrong, in Turkish.
pub fn explain_folder(folder: &Path, error: &io::Error) -> String {
    if is_blocked(folder) {
        format!(
            "“{}” bir klasör değil, dosya. O dosyanın adını değiştir veya onu başka yere taşı",
            folder.display()
        )
    } else {
        explain(error)
    }
}

/// Whether something that is no folder has its name.
fn is_blocked(folder: &Path) -> bool {
    folder.exists() && !folder.is_dir()
}

fn answer(folder: &Path, request: Request) -> Answer {
    match request {
        Request::List => {
            let coming = BUILT_IN.iter().map(|(name, json)| built_in(name, json));
            match list(folder) {
                // The user's own ones are what the list is opened for most often.
                Ok(mut own) => {
                    own.extend(coming);
                    Answer::Listed(own, None)
                }
                Err(error) => {
                    let problem = format!(
                        "Şablon klasörü okunamadı: {}.",
                        explain_folder(folder, &error)
                    );
                    Answer::Listed(coming.collect(), Some(problem))
                }
            }
        }
        Request::Save {
            name,
            config,
            overwrite,
        } => match save(folder, &name, &config, overwrite) {
            Ok(()) => Answer::Saved(name.trim().to_owned()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && !is_blocked(folder) => {
                Answer::Taken
            }
            Err(error) => Answer::Failed(format!(
                "Şablon kaydedilemedi: {}.",
                explain_folder(folder, &error)
            )),
        },
        Request::Delete(file) => match fs::remove_file(folder.join(file)) {
            Ok(()) => Answer::Deleted,
            // Somebody else was faster.
            Err(error) if error.kind() == io::ErrorKind::NotFound => Answer::Deleted,
            Err(error) => Answer::Failed(format!("Şablon silinemedi: {}.", explain(&error))),
        },
    }
}

fn built_in(name: &str, json: &str) -> Template {
    let (content, change) = split(parse(json.as_bytes()));
    Template {
        name: name.to_owned(),
        file: None,
        content,
        change,
    }
}

/// Everything that looks like a template, sorted by name.
fn list(folder: &Path) -> io::Result<Vec<Template>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && !is_blocked(folder) => {
            return Ok(Vec::new());
        }
        entries => entries?,
    };
    let mut templates = Vec::new();
    for entry in entries {
        let file = entry?.file_name();
        let Some(name) = file_name::decode(&file.to_string_lossy()) else {
            continue;
        };
        let content = read(&folder.join(&file))
            .map_err(|error| format!("Dosya okunamadı: {}.", explain(&error)))
            .and_then(|bytes| parse(&bytes));
        let (content, change) = split(content);
        templates.push(Template {
            name,
            file: Some(file),
            content,
            change,
        });
    }
    templates.sort_by_cached_key(|template| (template.name.to_lowercase(), template.file.clone()));
    Ok(templates)
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // One byte more tells a file that is too long.
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Settings and what had to change in them.
type Parsed = Result<(ProjectConfig, Option<String>), String>;

fn split(parsed: Parsed) -> (Result<ProjectConfig, String>, Option<String>) {
    match parsed {
        Ok((config, change)) => (Ok(config), change),
        Err(reason) => (Err(reason), None),
    }
}

fn parse(bytes: &[u8]) -> Parsed {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Dosya bir şablon olamayacak kadar büyük.".to_owned());
    }
    let text = str::from_utf8(bytes).map_err(|_| "Dosya bozulmuş.".to_owned())?;
    // Notepad may put a byte order mark in front.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut config = ProjectConfig::from_json(text).map_err(|error| error.to_string())?;
    let change = old::changes(text, &config);
    // It is for the next video, whatever version stored it.
    APP_VERSION.clone_into(&mut config.app_version);
    Ok((config, change))
}

fn save(folder: &Path, name: &str, config: &ProjectConfig, overwrite: bool) -> io::Result<()> {
    let file = file_name::encode(name).ok_or(io::ErrorKind::InvalidFilename)?;
    let json = config.to_json().map_err(io::Error::other)?;
    fs::create_dir_all(folder)?;
    let path = folder.join(file);
    if overwrite {
        return write_whole(&path, &json);
    }
    // The system itself refuses if there is one already, whatever the case of its letters.
    let mut file = fs::File::create_new(&path)?;
    let result = file
        .write_all(json.as_bytes())
        .and_then(|()| file.sync_all());
    if result.is_err() {
        drop(file);
        // Half a template of our own; there was none before.
        let _ = fs::remove_file(&path);
    }
    result
}

#[cfg(test)]
mod tests {
    use sekans_config::{BurstCondition, SqueezeEffect, styles};
    use sekans_sim::{FINALE_DURATION, Simulation, Snapshot};

    use super::*;
    use crate::settings::{ball_mut, old::tests::old_press, store::tests::TestFolder};

    fn config(seed: u64) -> ProjectConfig {
        let mut config = ProjectConfig {
            seed,
            ..Default::default()
        };
        config.texts.title = "Türkçe ğüşıöç İ".to_owned();
        let ball = ball_mut(&mut config);
        ball.arms
            .change_style(styles::ALL[styles::ALL.len() - 1], ball.ball_radius);
        ball.squeeze_effect = SqueezeEffect::Swell;
        ball.burst_condition = BurstCondition::GoalReached;
        config.sound.hit_volume = 0.3;
        config.sound.milestone_volume = 0.6;
        config.sound.finale_volume = 0.0;
        config
    }

    fn request(name: &str, seed: u64, overwrite: bool) -> Request {
        Request::Save {
            name: name.to_owned(),
            config: Box::new(config(seed)),
            overwrite,
        }
    }

    /// Without those that come with the application.
    fn listed(folder: &Path) -> Vec<Template> {
        match answer(folder, Request::List) {
            Answer::Listed(templates, None) => {
                let (own, others): (Vec<_>, Vec<_>) =
                    templates.into_iter().partition(|t| t.file.is_some());
                assert_eq!(others.len(), BUILT_IN.len());
                own
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn templates_come_back_under_their_names() {
        let folder = TestFolder::new();
        let nested = folder.0.join("yeni").join("sablonlar");
        assert_eq!(listed(&nested), []);
        assert!(!nested.exists(), "looking makes no folder");
        for (seed, name) in ["neon", "10/10?", "Çok topla"].into_iter().enumerate() {
            let saved = answer(&nested, request(name, seed as u64, false));
            assert_eq!(saved, Answer::Saved(name.to_owned()));
        }
        let templates = listed(&nested);
        let names: Vec<_> = templates.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["10/10?", "neon", "Çok topla"]);
        assert_eq!(templates[0].content, Ok(config(1)));

        let file = templates[1].file.clone().unwrap();
        assert_eq!(
            answer(&nested, Request::Delete(file.clone())),
            Answer::Deleted
        );
        assert_eq!(answer(&nested, Request::Delete(file)), Answer::Deleted);
        assert_eq!(listed(&nested).len(), 2);
    }

    #[test]
    fn nothing_is_overwritten_without_being_asked() {
        let folder = TestFolder::new();
        answer(&folder.0, request("Neon", 1, false));
        for name in ["Neon", " Neon ", "NEON"] {
            assert_eq!(answer(&folder.0, request(name, 2, false)), Answer::Taken);
        }
        assert_eq!(listed(&folder.0)[0].content, Ok(config(1)));
        let saved = answer(&folder.0, request("Neon", 2, true));
        assert_eq!(saved, Answer::Saved("Neon".to_owned()));
        assert_eq!(listed(&folder.0).len(), 1);
        assert_eq!(listed(&folder.0)[0].content, Ok(config(2)));
    }

    #[test]
    fn a_file_in_the_place_of_the_folder_is_named_as_the_reason() {
        let folder = TestFolder::new();
        let blocked = folder.0.join("sablonlar");
        fs::write(&blocked, "bir dosya").unwrap();
        let answers = [false, true].map(|over| answer(&blocked, request("x", 1, over)));
        for answer in answers.into_iter().chain([answer(&blocked, Request::List)]) {
            let (Answer::Failed(reason) | Answer::Listed(_, Some(reason))) = answer else {
                panic!("{answer:?}");
            };
            assert!(reason.contains("sablonlar” bir klasör değil"), "{reason}");
        }
        assert_eq!(fs::read(&blocked).unwrap(), b"bir dosya");
    }

    #[test]
    fn settings_with_problems_do_not_become_a_template() {
        let folder = TestFolder::new();
        let mut broken = config(1);
        ball_mut(&mut broken).ball_radius = 18.0;
        for overwrite in [false, true] {
            let save = Request::Save {
                name: "x".to_owned(),
                config: Box::new(broken.clone()),
                overwrite,
            };
            assert!(matches!(answer(&folder.0, save), Answer::Failed(_)));
        }
        assert_eq!(listed(&folder.0), []);
    }

    #[test]
    fn damaged_templates_say_why_and_do_not_hide_the_others() {
        let folder = TestFolder::new();
        let newer = br#"{"schema_version": 99}"#;
        let loud = br#"{"schema_version": 1, "sound": {"volume": 9}}"#;
        let huge = vec![b' '; MAX_BYTES as usize + 1];
        let cases: [(&str, &[u8], &str); 6] = [
            ("a", b"{\"schema_version\": 1, \"se", "bozuk"),
            ("b", b"\xff\xfe", "bozulmuş"),
            ("c", b"", "bozuk"),
            ("d", newer, "daha yeni"),
            ("e", loud, "9"),
            ("f", &huge, "büyük"),
        ];
        for (name, bytes, _) in &cases {
            fs::write(folder.0.join(format!("{name}.json")), bytes).unwrap();
        }
        fs::create_dir(folder.0.join("g.json")).unwrap();
        fs::write(folder.0.join("notlar.txt"), "x").unwrap();
        answer(&folder.0, request("z", 5, false));
        let templates = listed(&folder.0);
        assert_eq!(templates.len(), 8);
        for ((name, _, reason), template) in cases.iter().zip(&templates) {
            let problem = template.content.as_ref().unwrap_err();
            assert!(
                template.name == *name && problem.contains(reason),
                "{problem}"
            );
        }
        assert!(templates[6].content.is_err());
        assert_eq!(templates[7].content, Ok(config(5)));
    }

    #[test]
    fn old_and_hand_made_files_work() {
        let folder = TestFolder::new();
        let mut old = config(3);
        old.app_version = "0.0.1".to_owned();
        let json = format!("\u{feff}{}", old.to_json().unwrap());
        fs::write(folder.0.join("Elle.JSON"), json).unwrap();
        let templates = listed(&folder.0);
        assert_eq!(templates[0].name, "Elle");
        assert_eq!(templates[0].content, Ok(config(3)));
        assert_eq!(templates[0].change, None);

        fs::write(folder.0.join("Elle.JSON"), old_press(600.0)).unwrap();
        let templates = listed(&folder.0);
        assert!(templates[0].content.is_ok());
        let change = templates[0].change.as_ref().unwrap();
        assert!(change.contains("Kol uzunluğu"), "{change}");
    }

    #[test]
    fn the_thread_finishes_its_work_at_the_end() {
        let folder = TestFolder::new();
        let library = Library::start(folder.0.clone(), || {}).unwrap();
        library.ask(request("son", 4, false));
        drop(library);
        assert_eq!(listed(&folder.0).len(), 1);
    }

    #[test]
    fn the_built_in_templates_end_with_a_burst_after_about_40_seconds() {
        thread::scope(|scope| {
            for (name, json) in BUILT_IN {
                for seed in 1..=3 {
                    scope.spawn(move || {
                        let mut config = built_in(name, json).content.unwrap();
                        config.seed = seed;
                        let mut simulation = Simulation::from_config(&config).unwrap();
                        let (mut now, mut events) = (Snapshot::default(), Vec::new());
                        while now.finale.is_none() {
                            events.clear();
                            simulation.advance_frame(&mut events);
                            simulation.snapshot(&mut now);
                        }
                        let seconds = now.sim_time + f64::from(FINALE_DURATION);
                        println!("{name}, {seed}: {seconds:.1} s");
                        assert!(now.finale.unwrap().bursts, "{name}, {seed}");
                        assert!(
                            (34.0..=46.0).contains(&seconds),
                            "{name}, {seed}: {seconds}"
                        );
                    });
                }
            }
        });
    }

    #[test]
    fn the_built_in_templates_work() {
        for (name, json) in BUILT_IN {
            assert_eq!(built_in(name, json).content.err(), None, "{name}");
        }
    }
}
