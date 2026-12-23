//! The projects on disk, and the thread that reads and writes them.
//!
//! Every project is a JSON file that is named after it. Two running copies of Sekans may have the
//! same project open: before writing, the file is compared with what was last read or written
//! here. If somebody else changed it, theirs stays and ours gets a file of its own.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, TryLockError},
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

use sekans_config::APP_VERSION;
use sekans_project::Project;

use crate::{
    settings::store::{explain, rename_patiently, write_whole},
    templates::{explain_folder, file_name},
};

/// What a project without a name is called.
pub const NAMELESS: &str = "Adsız proje";
/// Longest name of a project, in characters. Its file name still fits when all of them are
/// characters that Windows does not allow.
pub const NAME_CHARS: usize = 60;
const MOST_WITH_ONE_NAME: u32 = 999;
/// Remembers which project was open last.
const LAST_FILE: &str = "son-acilan.txt";
/// Held while a file is compared and written.
const LOCK_FILE: &str = "kilit";
const LOCK_ATTEMPTS: u32 = 100;
const LOCK_PAUSE: Duration = Duration::from_millis(20);
/// Far more than hundreds of clips need.
const MAX_BYTES: u64 = 50_000_000;

/// A project in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub file: OsString,
    pub name: String,
    pub modified: Option<SystemTime>,
    pub is_open: bool,
    /// Length in frames, or why it cannot be opened, in Turkish.
    pub content: Result<u64, String>,
}

#[derive(Debug)]
pub enum Request {
    /// The number comes back with the answer.
    Save(u64, Box<Project>),
    List,
    OpenLast,
    Open(OsString),
    New,
    Copy(OsString),
    Delete(OsString),
}

/// Problems are in Turkish.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Saved {
        number: u64,
        /// `None` for an empty project, which gets no file.
        name: Option<String>,
        /// Somebody else had changed the file, so this one is new.
        has_split: bool,
    },
    NotSaved {
        number: u64,
        reason: String,
    },
    Listed(Vec<Entry>, Option<String>),
    Opened(Box<Project>),
    /// Start with an empty project, and what to tell the user.
    Blank(Option<String>),
    /// Copied or deleted.
    Done,
    Failed(String),
}

/// The project that is open here.
struct Open {
    file: OsString,
    /// What the file contained when it was last read or written here.
    bytes: Vec<u8>,
    /// The name it should have. The file has a number behind it if that was taken.
    wanted: String,
}

struct Shelf {
    folder: PathBuf,
    /// `None` until the project has a file.
    open: Option<Open>,
}

impl Shelf {
    /// Returns the name it got and whether somebody else had changed the file.
    fn save(&mut self, project: &Project) -> io::Result<Option<(String, bool)>> {
        if self.open.is_none() && is_blank(project) {
            return Ok(None);
        }
        fs::create_dir_all(&self.folder)?;
        let _lock = self.lock()?;
        let (mut is_ours, mut has_split) = (false, false);
        if let Some(open) = &self.open {
            match fs::read(self.folder.join(&open.file)) {
                Ok(bytes) => {
                    is_ours = bytes == open.bytes;
                    has_split = !is_ours;
                }
                // Renamed or deleted by somebody else. It is still open here, so it is kept.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let own = self.open.as_mut().filter(|_| is_ours);
        let wanted = wanted_name(&project.name);
        let file = match &own {
            Some(own) if own.wanted == wanted => own.file.clone(),
            own => {
                let own = own.as_ref().map(|own| self.folder.join(&own.file));
                free_file(&self.folder, &wanted, own.as_deref())?
            }
        };
        let name = shown_name(&file);
        let json = to_json(project, &name)?;
        let path = self.folder.join(&file);
        let mut is_written = false;
        if let Some(own) = own {
            if own.file != file {
                rename_patiently(&self.folder.join(&own.file), &path)?;
                own.file.clone_from(&file);
            }
            is_written = own.bytes == json.as_bytes();
        }
        if !is_written {
            write_whole(&path, &json)?;
        }
        self.open = Some(Open {
            file,
            bytes: json.into_bytes(),
            wanted,
        });
        self.remember();
        Ok(Some((name, has_split)))
    }

    /// Only one running copy of Sekans at a time. The system lets go of it when that one ends,
    /// however that happens.
    fn lock(&self) -> io::Result<fs::File> {
        let mut options = fs::OpenOptions::new();
        let options = options.create(true).write(true).truncate(false);
        let file = options.open(self.folder.join(LOCK_FILE))?;
        for _ in 0..LOCK_ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => thread::sleep(LOCK_PAUSE),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
        Err(io::ErrorKind::PermissionDenied.into())
    }

    /// Remembers the open project for the next start. Without that the newest one is opened.
    fn remember(&self) {
        let path = self.folder.join(LAST_FILE);
        if let Some(open) = &self.open
            && let Some(file) = open.file.to_str()
            && fs::read_to_string(&path).ok().as_deref() != Some(file)
        {
            let _ = write_whole(&path, file);
        }
    }

    fn open(&mut self, file: &OsStr) -> Result<Project, String> {
        let (mut project, bytes) = read(&self.folder.join(file))?;
        // The file may have been renamed by hand.
        project.name = shown_name(file);
        self.open = Some(Open {
            file: file.to_owned(),
            bytes,
            wanted: wanted_name(&project.name),
        });
        self.remember();
        Ok(project)
    }

    fn open_last(&mut self) -> Answer {
        let last = fs::read_to_string(self.folder.join(LAST_FILE)).ok();
        let last = last.map(OsString::from).filter(|file| {
            // Nothing outside of the folder.
            Path::new(file).file_name() == Some(file) && self.folder.join(file).is_file()
        });
        let last = last.or_else(|| {
            let entries = self.list().ok()?;
            let mut usable = entries.into_iter().filter(|entry| entry.content.is_ok());
            usable.next().map(|entry| entry.file)
        });
        let Some(file) = last else {
            return Answer::Blank(None);
        };
        match self.open(&file) {
            Ok(project) => Answer::Opened(Box::new(project)),
            Err(reason) => Answer::Blank(Some(format!(
                "Son projen “{}” açılamadı. {reason} Dosyasına dokunulmadı; “Projeler” \
                 listesinde duruyor.",
                shown_name(&file)
            ))),
        }
    }

    /// The newest first.
    fn list(&self) -> io::Result<Vec<Entry>> {
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound && !self.folder.exists() => {
                return Ok(Vec::new());
            }
            files => files?,
        };
        let mut entries = Vec::new();
        for found in files {
            let found = found?;
            let file = found.file_name();
            let Some(name) = file_name::decode(&file.to_string_lossy()) else {
                continue;
            };
            entries.push(Entry {
                name,
                modified: found.metadata().and_then(|data| data.modified()).ok(),
                is_open: self.is_open(&file),
                content: read(&found.path()).map(|(project, _)| project.duration()),
                file,
            });
        }
        entries.sort_by(|a, b| (b.modified, &a.name).cmp(&(a.modified, &b.name)));
        Ok(entries)
    }

    fn is_open(&self, file: &OsStr) -> bool {
        self.open.as_ref().is_some_and(|open| {
            is_same_file(&self.folder.join(&open.file), &self.folder.join(file))
        })
    }

    fn copy(&self, file: &OsStr) -> Result<(), String> {
        let (project, _) = read(&self.folder.join(file))?;
        let ending = " kopyası";
        let room = NAME_CHARS - ending.chars().count();
        let name: String = shown_name(file).chars().take(room).collect();
        let write = || {
            let _lock = self.lock()?;
            let copy = free_file(&self.folder, &format!("{}{ending}", name.trim_end()), None)?;
            let json = to_json(&project, &shown_name(&copy))?;
            write_whole(&self.folder.join(copy), &json)
        };
        write().map_err(|error| format!("Kopya oluşturulamadı: {}.", explain(&error)))
    }

    /// Whether it was the open one.
    fn delete(&mut self, file: &OsStr) -> Result<bool, String> {
        let is_open = self.is_open(file);
        match fs::remove_file(self.folder.join(file)) {
            // Somebody else was faster.
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(format!("Proje silinemedi: {}.", explain(&error)));
            }
            _ => {}
        }
        if is_open {
            self.open = None;
        }
        Ok(is_open)
    }

    /// Everything but saving. `unsaved` is why the open project could not be saved before.
    fn answer(&mut self, request: Request, unsaved: Option<&str>) -> Answer {
        if let (Request::Open(_) | Request::New, Some(reason)) = (&request, unsaved) {
            return Answer::Failed(format!(
                "Açık olan proje kaydedilemediği için kapatılmadı: {reason}."
            ));
        }
        let done =
            |result: Result<(), String>| result.map_or_else(Answer::Failed, |()| Answer::Done);
        match request {
            Request::Save(..) | Request::List => match self.list() {
                Ok(entries) => Answer::Listed(entries, None),
                Err(error) => {
                    let reason = explain_folder(&self.folder, &error);
                    let problem = format!("Proje klasörü okunamadı: {reason}.");
                    Answer::Listed(Vec::new(), Some(problem))
                }
            },
            Request::OpenLast => self.open_last(),
            Request::Open(file) => self.open(&file).map_or_else(
                |reason| Answer::Failed(format!("Proje açılamadı. {reason}")),
                |project| Answer::Opened(Box::new(project)),
            ),
            Request::New => {
                self.open = None;
                Answer::Blank(None)
            }
            Request::Copy(file) => done(self.copy(&file)),
            Request::Delete(file) => match self.delete(&file) {
                Ok(true) => Answer::Blank(None),
                result => done(result.map(|_| ())),
            },
        }
    }
}

/// Nothing that would be a loss.
fn is_blank(project: &Project) -> bool {
    project.name.trim().is_empty()
        && project.clips().is_empty()
        && project.texts().is_empty()
        && project.sounds().is_empty()
}

fn wanted_name(name: &str) -> String {
    let name: String = name.trim().chars().take(NAME_CHARS).collect();
    match name.trim_end() {
        "" => NAMELESS.to_owned(),
        name => name.to_owned(),
    }
}

fn shown_name(file: &OsStr) -> String {
    let file = file.to_string_lossy();
    file_name::decode(&file).unwrap_or_else(|| file.into_owned())
}

/// The first file name for this that no other project has. The one at `own` may have it.
fn free_file(folder: &Path, name: &str, own: Option<&Path>) -> io::Result<OsString> {
    for number in 1..=MOST_WITH_ONE_NAME {
        let name = match number {
            1 => name.to_owned(),
            _ => format!("{name} {number}"),
        };
        let file = file_name::encode(&name).ok_or(io::ErrorKind::InvalidFilename)?;
        let path = folder.join(&file);
        if !path.try_exists()? || own.is_some_and(|own| is_same_file(own, &path)) {
            return Ok(file.into());
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Asks the system, which knows best when two names mean the same.
fn is_same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn to_json(project: &Project, name: &str) -> io::Result<String> {
    let mut project = project.clone();
    name.clone_into(&mut project.name);
    APP_VERSION.clone_into(&mut project.app_version);
    project.to_json().map_err(io::Error::other)
}

/// The project and the content of its file, or why it cannot be used, in Turkish.
fn read(path: &Path) -> Result<(Project, Vec<u8>), String> {
    let mut bytes = Vec::new();
    // One byte more tells a file that is too long.
    fs::File::open(path)
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Dosya okunamadı: {}.", explain(&error)))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Dosya bir proje olamayacak kadar büyük.".to_owned());
    }
    let text = str::from_utf8(&bytes).map_err(|_| "Proje dosyası bozulmuş.".to_owned())?;
    // Notepad may put a byte order mark in front.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let project = Project::from_json(text).map_err(|error| {
        // There may be a line for every item.
        let lines = error.to_string();
        lines.lines().next().unwrap_or_default().to_owned()
    })?;
    Ok((project, bytes))
}

/// Works on the projects on a thread of its own.
pub struct Keeper {
    /// `None` after [`finish`](Self::finish).
    requests: Option<Sender<Request>>,
    answers: Receiver<Answer>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    /// Changes are written once there was none for the time `pause`, and before anything else is
    /// done. `wake` is called after every answer.
    pub fn start(
        folder: PathBuf,
        pause: Duration,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (requests, incoming) = mpsc::channel();
        let (outgoing, answers) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("projects".to_owned())
            .spawn(move || {
                let shelf = Shelf { folder, open: None };
                work(shelf, &incoming, pause, |answer| {
                    // Nobody listens any more when the application closes.
                    let _ = outgoing.send(answer);
                    wake();
                });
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

    /// Returns at once. `Err` when there will be no more answers.
    pub fn answer(&self) -> Result<Option<Answer>, ()> {
        match self.answers.try_recv() {
            Ok(answer) => Ok(Some(answer)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }

    /// Writes what is left and waits for it.
    pub fn finish(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            // A panic over there has already been reported by the panic hook.
            let _ = thread.join();
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.finish();
    }
}

fn work(mut shelf: Shelf, incoming: &Receiver<Request>, pause: Duration, reply: impl Fn(Answer)) {
    // Stays until it is written.
    let mut unsaved: Option<(u64, Box<Project>)> = None;
    let save = |shelf: &mut Shelf, unsaved: &mut Option<(u64, Box<Project>)>| {
        let (number, project) = unsaved.as_ref()?;
        let number = *number;
        match shelf.save(project) {
            Ok(saved) => {
                *unsaved = None;
                let (name, has_split) =
                    saved.map_or((None, false), |(name, has_split)| (Some(name), has_split));
                reply(Answer::Saved {
                    number,
                    name,
                    has_split,
                });
                None
            }
            Err(error) => {
                let reason = explain_folder(&shelf.folder, &error);
                reply(Answer::NotSaved {
                    number,
                    reason: reason.clone(),
                });
                Some(reason)
            }
        }
    };
    while let Ok(first) = incoming.recv() {
        let mut next = Some(first);
        // Someone who never pauses should not lose everything in a power cut.
        let deadline = Instant::now() + pause * 10;
        while let Some(Request::Save(number, project)) = next {
            unsaved = Some((number, project));
            let left = deadline.saturating_duration_since(Instant::now());
            next = incoming.recv_timeout(pause.min(left)).ok();
        }
        // What is deleted needs no saving.
        let is_doomed = matches!(&next, Some(Request::Delete(file)) if shelf.is_open(file));
        let problem = if is_doomed {
            None
        } else {
            save(&mut shelf, &mut unsaved)
        };
        let Some(request) = next else {
            continue;
        };
        let changes_list = matches!(request, Request::Copy(_) | Request::Delete(_));
        let answer = shelf.answer(request, problem.as_deref());
        if is_doomed && matches!(answer, Answer::Blank(_)) {
            unsaved = None;
        }
        reply(answer);
        if changes_list {
            reply(shelf.answer(Request::List, None));
        }
    }
    // The last chance before the application closes.
    save(&mut shelf, &mut unsaved);
}

#[cfg(test)]
mod tests {
    use std::{env, process::Command, sync::atomic};

    use sekans_project::TextLayer;

    use super::*;
    use crate::settings::store::tests::TestFolder;

    fn shelf(folder: &TestFolder) -> Shelf {
        Shelf {
            folder: folder.0.join("projeler"),
            open: None,
        }
    }

    /// Has one text of this length.
    fn project(name: &str, length: u64) -> Project {
        let mut project = Project::new(name);
        project.add_text(TextLayer::new("a", 0, length)).unwrap();
        project
    }

    fn length(project: &Project) -> u64 {
        project.texts()[0].length
    }

    /// The name it got.
    fn save(shelf: &mut Shelf, project: &Project) -> String {
        shelf.save(project).unwrap().unwrap().0
    }

    fn names(shelf: &Shelf) -> Vec<String> {
        let entries = shelf.list().unwrap();
        let mut names: Vec<_> = entries.into_iter().map(|entry| entry.name).collect();
        names.sort();
        names
    }

    fn stored(shelf: &Shelf, name: &str) -> Project {
        let file = file_name::encode(name).unwrap();
        read(&shelf.folder.join(file)).unwrap().0
    }

    #[test]
    fn an_empty_project_without_a_name_makes_no_file() {
        let folder = TestFolder::new();
        let mut shelf = shelf(&folder);
        assert_eq!(shelf.save(&Project::new(" ")).unwrap(), None);
        assert!(!shelf.folder.exists());
        assert_eq!(shelf.open_last(), Answer::Blank(None));
        assert!(!shelf.folder.exists());
        assert_eq!(shelf.list().unwrap(), []);
        assert_eq!(save(&mut shelf, &Project::new("Tatil")), "Tatil");
    }

    #[test]
    fn projects_without_a_name_are_counted() {
        let folder = TestFolder::new();
        for name in ["Adsız proje", "Adsız proje 2", "Adsız proje 3"] {
            let mut shelf = shelf(&folder);
            assert_eq!(save(&mut shelf, &project("", 5)), name);
            // Saving again changes nothing.
            assert_eq!(save(&mut shelf, &project("", 6)), name);
            assert_eq!(length(&stored(&shelf, name)), 6);
        }
        let mut shelf = shelf(&folder);
        shelf.open("Adsız proje 3.json".as_ref()).unwrap();
        fs::remove_file(shelf.folder.join("Adsız proje.json")).unwrap();
        assert_eq!(
            save(&mut shelf, &project("Adsız proje 3", 7)),
            "Adsız proje 3"
        );
    }

    #[test]
    fn a_new_name_renames_the_file_and_never_takes_another_one() {
        let folder = TestFolder::new();
        let mut other = shelf(&folder);
        save(&mut other, &project("Tatil", 1));
        let mut shelf = shelf(&folder);
        save(&mut shelf, &project("Düğün", 2));
        assert_eq!(save(&mut shelf, &project("tatil", 3)), "tatil 2");
        assert_eq!(names(&shelf), ["Tatil", "tatil 2"]);
        assert_eq!(length(&stored(&shelf, "Tatil")), 1);
        assert_eq!(length(&stored(&shelf, "tatil 2")), 3);
        // It keeps its number, although the name is free now.
        fs::remove_file(shelf.folder.join("Tatil.json")).unwrap();
        assert_eq!(save(&mut shelf, &project("tatil", 4)), "tatil 2");
        // Characters that Windows forbids, and only the case of a letter.
        assert_eq!(
            save(&mut shelf, &project("Kaç top? 10/10", 5)),
            "Kaç top? 10/10"
        );
        assert_eq!(
            save(&mut shelf, &project("KAÇ top? 10/10", 6)),
            "KAÇ top? 10/10"
        );
        assert_eq!(names(&shelf), ["KAÇ top? 10/10"]);
        let long = "?".repeat(NAME_CHARS + 20);
        assert_eq!(save(&mut shelf, &project(&long, 7)), long[..NAME_CHARS]);
        assert_eq!(names(&shelf).len(), 1);
    }

    #[test]
    fn what_somebody_else_changed_stays() {
        let folder = TestFolder::new();
        let mut first = shelf(&folder);
        save(&mut first, &project("Tatil", 1));
        let mut second = shelf(&folder);
        assert_eq!(length(&second.open("Tatil.json".as_ref()).unwrap()), 1);
        save(&mut first, &project("Tatil", 2));
        let saved = second.save(&project("Tatil", 3)).unwrap();
        assert_eq!(saved, Some(("Tatil 2".to_owned(), true)));
        // From now on both have a file of their own.
        assert_eq!(
            first.save(&project("Tatil", 4)).unwrap(),
            Some(("Tatil".to_owned(), false))
        );
        let saved = second.save(&project("Tatil", 5)).unwrap();
        assert_eq!(saved, Some(("Tatil 2".to_owned(), false)));
        assert_eq!(length(&stored(&first, "Tatil")), 4);
        assert_eq!(length(&stored(&first, "Tatil 2")), 5);

        // Renamed or deleted over there: what is open here comes back.
        assert_eq!(second.delete("Tatil.json".as_ref()), Ok(false));
        assert_eq!(
            first.save(&project("Tatil", 6)).unwrap(),
            Some(("Tatil".to_owned(), false))
        );
        assert_eq!(length(&stored(&first, "Tatil")), 6);
    }

    #[test]
    fn two_running_copies_wait_for_each_other() {
        let folder = TestFolder::new();
        let start = project("Tatil", 1);
        save(&mut shelf(&folder), &start);
        let threads: Vec<_> = (0..4)
            .map(|number| {
                let mut shelf = shelf(&folder);
                shelf.open("Tatil.json".as_ref()).unwrap();
                thread::spawn(move || {
                    for step in 0..5 {
                        save(&mut shelf, &project("Tatil", 100 * (number + 1) + step));
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let entries = shelf(&folder).list().unwrap();
        let mut lengths: Vec<_> = entries
            .iter()
            .map(|entry| length(&stored(&shelf(&folder), &entry.name)))
            .collect();
        lengths.sort_unstable();
        assert_eq!(lengths, [104, 204, 304, 404], "nothing is lost");
    }

    #[test]
    fn the_last_project_comes_back() {
        let folder = TestFolder::new();
        for (name, length) in [("Bir", 1), ("İki", 2)] {
            save(&mut shelf(&folder), &project(name, length));
        }
        let opened = |answer: Answer| match answer {
            Answer::Opened(project) => project.name,
            answer => panic!("{answer:?}"),
        };
        assert_eq!(opened(shelf(&folder).open_last()), "İki");
        // Also when it was only looked at.
        shelf(&folder).open("Bir.json".as_ref()).unwrap();
        assert_eq!(opened(shelf(&folder).open_last()), "Bir");
        // The newest one if that is gone, or if nobody knows. Nothing outside of the folder.
        fs::remove_file(folder.0.join("projeler/Bir.json")).unwrap();
        assert_eq!(opened(shelf(&folder).open_last()), "İki");
        fs::write(folder.0.join("başka.json"), "{").unwrap();
        fs::write(folder.0.join("projeler").join(LAST_FILE), "../başka.json").unwrap();
        assert_eq!(opened(shelf(&folder).open_last()), "İki");
    }

    #[test]
    fn unusable_projects_are_explained_and_never_touched() {
        let folder = TestFolder::new();
        let mut shelf = shelf(&folder);
        save(&mut shelf, &project("İyi", 9));
        let whole = project("Yarım", 1).to_json().unwrap();
        let version = format!("\"schema_version\": {}", sekans_project::SCHEMA_VERSION);
        let newer = whole.replacen(&version, "\"schema_version\": 99", 1);
        assert_ne!(newer, whole);
        let cases: [(&str, &[u8], &str); 5] = [
            (
                "Yarım",
                &whole.as_bytes()[..whole.len() / 2],
                "yarım kalmış",
            ),
            ("Boş", b"", "yarım kalmış"),
            ("Karışık", b"\xff\xfe\x00{", "bozulmuş"),
            ("Yeni", newer.as_bytes(), "daha yeni bir sürümüyle"),
            ("Eksik", b"{\"schema_version\": 1}", "alan eksik"),
        ];
        for (name, bytes, reason) in cases {
            let file = format!("{name}.json");
            let path = shelf.folder.join(&file);
            fs::write(&path, bytes).unwrap();
            let entries = shelf.list().unwrap();
            let entry = entries.iter().find(|entry| entry.name == name).unwrap();
            assert!(
                entry.content.as_ref().unwrap_err().contains(reason),
                "{entry:?}"
            );
            for request in [
                Request::Open(file.clone().into()),
                Request::Copy(file.clone().into()),
            ] {
                let Answer::Failed(problem) = shelf.answer(request, None) else {
                    panic!("{name}");
                };
                assert!(problem.contains(reason), "{problem}");
            }
            assert!(shelf.is_open("İyi.json".as_ref()), "it stays open");

            // As the last one it is only mentioned, and its name is taken.
            fs::write(shelf.folder.join(LAST_FILE), &file).unwrap();
            let mut next = Shelf {
                folder: shelf.folder.clone(),
                open: None,
            };
            let Answer::Blank(Some(notice)) = next.open_last() else {
                panic!("{name}");
            };
            assert!(notice.contains(name) && notice.contains(reason), "{notice}");
            assert_eq!(save(&mut next, &project(name, 5)), format!("{name} 2"));
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(length(&stored(&shelf, "İyi")), 9);
    }

    #[test]
    fn copies_have_names_of_their_own() {
        let folder = TestFolder::new();
        let mut shelf = shelf(&folder);
        save(&mut shelf, &project("Tatil", 1));
        for _ in 0..2 {
            shelf.copy("Tatil.json".as_ref()).unwrap();
        }
        assert_eq!(names(&shelf), ["Tatil", "Tatil kopyası", "Tatil kopyası 2"]);
        let copy = stored(&shelf, "Tatil kopyası 2");
        assert_eq!((copy.name.as_str(), length(&copy)), ("Tatil kopyası 2", 1));
        assert!(shelf.is_open("Tatil.json".as_ref()));
    }

    #[test]
    fn saving_notes_the_version_and_opening_writes_nothing() {
        let folder = TestFolder::new();
        let mut shelf = shelf(&folder);
        save(&mut shelf, &project("Eski", 1));
        let path = shelf.folder.join("Eski.json");
        let mut old = stored(&shelf, "Eski");
        old.app_version = "0.0.1".to_owned();
        // Notepad may put a byte order mark in front.
        fs::write(&path, format!("\u{feff}{}", old.to_json().unwrap())).unwrap();
        let before = fs::read(&path).unwrap();
        let mut opened = shelf.open("Eski.json".as_ref()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        opened.add_text(TextLayer::new("b", 0, 1)).unwrap();
        assert_eq!(
            shelf.save(&opened).unwrap(),
            Some(("Eski".to_owned(), false))
        );
        assert_eq!(stored(&shelf, "Eski").app_version, APP_VERSION);
    }

    #[test]
    fn what_a_power_cut_leaves_behind_does_no_harm() {
        let folder = TestFolder::new();
        let mut shelf = shelf(&folder);
        save(&mut shelf, &project("Tatil", 1));
        fs::write(shelf.folder.join("Tatil.4242.tmp"), "{\"schema_ver").unwrap();
        assert_eq!(names(&shelf), ["Tatil"]);
        assert!(matches!(shelf.open_last(), Answer::Opened(_)));
        save(&mut shelf, &project("Tatil", 2));
        assert_eq!(length(&stored(&shelf, "Tatil")), 2);
    }

    const KILLED_FOLDER: &str = "SEKANS_TEST_KILLED_FOLDER";

    #[test]
    #[ignore = "bir başka testin öldürdüğü yardımcı"]
    fn saves_until_it_is_killed() {
        let Some(folder) = env::var_os(KILLED_FOLDER) else {
            return;
        };
        let folder = PathBuf::from(folder);
        let mut shelf = Shelf { folder, open: None };
        for length in 1..=u64::MAX {
            let mut project = project("Tatil", length);
            // Large enough to be caught in the middle of it.
            for _ in 0..2000 {
                project.add_text(TextLayer::new("b", 0, length)).unwrap();
            }
            save(&mut shelf, &project);
        }
    }

    #[test]
    fn a_killed_application_leaves_a_whole_project() {
        for round in 0..4 {
            let folder = TestFolder::new();
            let shelf = shelf(&folder);
            let name = "editor::shelf::tests::saves_until_it_is_killed";
            let mut child = Command::new(env::current_exe().unwrap())
                .args(["--ignored", "--exact", name])
                .env(KILLED_FOLDER, &shelf.folder)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let path = shelf.folder.join("Tatil.json");
            let start = Instant::now();
            while !path.exists() && start.elapsed().as_secs() < 60 {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(37 * round));
            child.kill().unwrap();
            child.wait().unwrap();
            let project = stored(&shelf, "Tatil");
            assert!(
                project
                    .texts()
                    .iter()
                    .all(|text| text.length == length(&project))
            );
            assert_eq!(project.texts().len(), 2001);
            // The lock went with it.
            let mut shelf = shelf;
            shelf.open("Tatil.json".as_ref()).unwrap();
            save(&mut shelf, &super::tests::project("Tatil", 1));
        }
    }

    fn wait(keeper: &Keeper) -> Answer {
        let start = Instant::now();
        while start.elapsed().as_secs() < 30 {
            if let Some(answer) = keeper.answer().unwrap() {
                return answer;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("no answer");
    }

    fn saved(number: u64, name: &str) -> Answer {
        Answer::Saved {
            number,
            name: Some(name.to_owned()),
            has_split: false,
        }
    }

    #[test]
    fn quick_changes_are_written_once_and_before_everything_else() {
        let folder = TestFolder::new();
        let answers = std::sync::Arc::new(atomic::AtomicU32::new(0));
        let counter = answers.clone();
        let path = folder.0.join("projeler");
        let mut keeper = Keeper::start(path, Duration::from_millis(400), move || {
            counter.fetch_add(1, atomic::Ordering::SeqCst);
        })
        .unwrap();
        let change = |number| Request::Save(number, Box::new(project("Bir", number)));
        for number in 1..=200 {
            keeper.ask(change(number));
        }
        assert_eq!(wait(&keeper), saved(200, "Bir"));
        assert_eq!(answers.load(atomic::Ordering::SeqCst), 1);

        // The other project does not get what was changed in this one.
        keeper.ask(change(201));
        keeper.ask(Request::New);
        assert_eq!(wait(&keeper), saved(201, "Bir"));
        assert_eq!(wait(&keeper), Answer::Blank(None));
        keeper.ask(Request::Save(202, Box::new(project("", 1))));
        assert_eq!(wait(&keeper), saved(202, "Adsız proje"));
        keeper.ask(Request::Open("Bir.json".into()));
        let Answer::Opened(first) = wait(&keeper) else {
            panic!("not opened");
        };
        assert_eq!(length(&first), 201);

        // What is deleted does not come back.
        keeper.ask(change(203));
        keeper.ask(Request::Delete("Bir.json".into()));
        assert_eq!(wait(&keeper), Answer::Blank(None));
        let Answer::Listed(entries, None) = wait(&keeper) else {
            panic!("not listed");
        };
        assert_eq!(entries.len(), 1);

        // Closing waits for the last change.
        keeper.ask(change(204));
        keeper.finish();
        assert_eq!(length(&stored(&shelf(&folder), "Bir")), 204);
    }

    #[test]
    fn a_project_that_cannot_be_saved_stays_open() {
        let folder = TestFolder::new();
        let path = folder.0.join("projeler");
        // A file where the folder should be.
        fs::write(&path, "").unwrap();
        let pause = Duration::from_millis(5);
        let mut keeper = Keeper::start(path.clone(), pause, || {}).unwrap();
        keeper.ask(Request::Save(1, Box::new(project("Bir", 1))));
        let is_explained = |answer: Answer| {
            let Answer::NotSaved { number: 1, reason } = answer else {
                panic!("{answer:?}");
            };
            assert!(reason.contains("klasör değil"), "{reason}");
        };
        is_explained(wait(&keeper));
        keeper.ask(Request::New);
        is_explained(wait(&keeper));
        let Answer::Failed(problem) = wait(&keeper) else {
            panic!("it was closed");
        };
        assert!(problem.contains("kapatılmadı"), "{problem}");
        // It is made up for as soon as it works.
        fs::remove_file(&path).unwrap();
        keeper.finish();
        assert_eq!(length(&stored(&shelf(&folder), "Bir")), 1);
    }
}
