//! Keeps everything ready that the preview of a project needs: a small copy of every source, and
//! the sound of the parts that do not run at normal speed.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread::{self, JoinHandle},
};

use sekans_export::{
    CancelToken,
    media::SAMPLES_PER_FRAME,
    project::{PlannedSound, SoundOrigin, sounds},
};
use sekans_project::{Project, Source};

use super::workshop::SmallCopy;
use crate::{error_report, sound::Tape, threads::wait_for};

/// So many copies are made at once. Each keeps the graphics card or the processor busy.
const MOST_COPIES: usize = 2;
/// Sounds do not wait for them.
const MOST_SOUNDS: usize = 1;
/// Seconds without a change after which a sound is worth the work. A slider changes it with every
/// frame.
const PAUSE: f64 = 0.3;

/// Something that has to be made.
#[derive(Debug, Clone)]
pub enum Order {
    Copy(Source),
    Sound(Part),
}

/// The sound of `frames` frames of the timeline, from frame `from` of the source on.
#[derive(Debug, Clone)]
pub struct Part {
    pub source: Source,
    pub from: u32,
    pub frames: u64,
    /// Percent, not 100.
    pub speed: u32,
}

impl Order {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Copy(a), Self::Copy(b)) => is_same(a, b),
            (Self::Sound(a), Self::Sound(b)) => {
                (a.from, a.frames, a.speed) == (b.from, b.frames, b.speed)
                    && is_same(&a.source, &b.source)
            }
            _ => false,
        }
    }

    fn source(&self) -> &Source {
        match self {
            Self::Copy(source) => source,
            Self::Sound(part) => &part.source,
        }
    }

    fn is_copy(&self) -> bool {
        matches!(self, Self::Copy(_))
    }
}

/// Mostly the same settings are also in the same place, which is faster to compare.
fn is_same(a: &Source, b: &Source) -> bool {
    match (a, b) {
        (Source::Simulation(a), Source::Simulation(b)) => Arc::ptr_eq(a, b) || a == b,
        _ => a == b,
    }
}

#[derive(Debug, Clone)]
pub enum Product {
    Copy(Arc<SmallCopy>),
    Tape(Arc<Tape>),
}

/// Called with the number of finished frames and of all frames, if that is known.
pub type Report<'a> = &'a mut (dyn FnMut(u64, Option<u64>) + Send);

/// Makes what is ordered, on any thread.
pub trait Maker: Send + Sync + 'static {
    /// Takes long. The error is a message in Turkish.
    fn make(&self, order: &Order, cancel: &CancelToken, report: Report) -> Result<Product, String>;

    /// Deletes a damaged copy.
    fn discard(&self, copy: &SmallCopy);

    /// Deletes old copies when there are too many, but none of these.
    fn tidy(&self, used: &[PathBuf]);
}

/// What there is of a source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Copy<'a> {
    Waiting,
    /// The finished share from 0 to 1, if it is known.
    Working(Option<f32>),
    Ready(&'a Arc<SmallCopy>),
    /// Message in Turkish.
    Failed(&'a str),
}

struct Entry {
    order: Order,
    /// When it was ordered.
    since: f64,
    state: State,
    /// A damaged copy that has to go first.
    damaged: Option<Arc<SmallCopy>>,
    /// Making it again did not help either.
    was_damaged: bool,
    /// The file was not there at the last look.
    was_missing: bool,
}

enum State {
    Waiting,
    Working(Job),
    Ready(Product),
    Failed(String),
}

struct Job {
    cancel: CancelToken,
    progress: Arc<Progress>,
    outcome: Receiver<Result<Product, String>>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct Progress {
    done: AtomicU64,
    /// 0 as long as it is unknown.
    total: AtomicU64,
}

impl Progress {
    fn share(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed);
        (total > 0).then(|| done.min(total) as f32 / total as f32)
    }
}

pub struct Preparations {
    /// `None` when nothing is made any more.
    maker: Option<Arc<dyn Maker>>,
    /// In the order of the project.
    entries: Vec<Entry>,
    /// Cancelled, but still at work.
    ending: Vec<(bool, JoinHandle<()>)>,
    tidying: Option<JoinHandle<()>>,
    needs_tidying: bool,
    revision: Option<u64>,
    /// Grows whenever something becomes ready or is no longer there.
    version: u64,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Preparations {
    /// `wake` is called when something is finished.
    pub fn new(maker: Arc<dyn Maker>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with(Some(maker), Arc::new(wake))
    }

    /// Nothing ever gets ready.
    #[cfg(test)]
    pub fn none() -> Self {
        Self::with(None, Arc::new(|| {}))
    }

    fn with(maker: Option<Arc<dyn Maker>>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            maker,
            entries: Vec::new(),
            ending: Vec::new(),
            tidying: None,
            needs_tidying: true,
            revision: None,
            version: 0,
            wake,
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// The revisions of another project follow.
    pub fn forget_revision(&mut self) {
        self.revision = None;
    }

    /// Call it once in every frame. `frame` is the one that is shown, `missing` are the files that
    /// are known to be gone, and `now` is any clock in seconds.
    pub fn update(
        &mut self,
        project: &Project,
        revision: u64,
        frame: u64,
        missing: &BTreeSet<String>,
        now: f64,
    ) {
        if self.maker.is_none() {
            return;
        }
        self.collect();
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            self.follow(project, now);
        }
        for entry in &mut self.entries {
            if let Source::Video { path } = entry.order.source() {
                let is_missing = missing.contains(path);
                let is_back = std::mem::replace(&mut entry.was_missing, is_missing) && !is_missing;
                if is_back && matches!(entry.state, State::Failed(_)) {
                    entry.state = State::Waiting;
                }
            }
        }
        self.start(project, frame, now);
    }

    /// Takes in what the threads have finished.
    fn collect(&mut self) {
        self.ending.retain(|(_, thread)| !thread.is_finished());
        if self.tidying.as_ref().is_some_and(JoinHandle::is_finished) {
            self.tidying = None;
        }
        for entry in &mut self.entries {
            let State::Working(job) = &entry.state else {
                continue;
            };
            let outcome = match job.outcome.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err(CRASHED.to_owned()),
            };
            entry.state = match outcome {
                Ok(product) => {
                    self.version += 1;
                    self.needs_tidying |= matches!(product, Product::Copy(_));
                    State::Ready(product)
                }
                Err(message) => State::Failed(message),
            };
        }
    }

    /// Orders what is new in the project and cancels what is no longer in it.
    fn follow(&mut self, project: &Project, now: f64) {
        let mut old = std::mem::take(&mut self.entries);
        for order in orders(project) {
            if self.entries.iter().any(|entry| entry.order.is(&order)) {
                continue;
            }
            let known = old.iter().position(|entry| entry.order.is(&order));
            self.entries.push(match known {
                Some(index) => old.swap_remove(index),
                None => Entry {
                    order,
                    since: now,
                    state: State::Waiting,
                    damaged: None,
                    was_damaged: false,
                    was_missing: false,
                },
            });
        }
        for entry in old {
            let stands_in = |other: &Entry| {
                !matches!(other.state, State::Ready(_))
                    && covers(&entry.order, &other.order).is_some()
            };
            match entry.state {
                State::Working(job) => {
                    job.cancel.cancel();
                    self.ending.push((entry.order.is_copy(), job.thread));
                }
                // Better than silence until the right one is there.
                State::Ready(Product::Tape(_)) if self.entries.iter().any(stands_in) => {
                    self.entries.push(entry);
                }
                State::Ready(_) => self.version += 1,
                State::Waiting | State::Failed(_) => {}
            }
        }
    }

    fn start(&mut self, project: &Project, frame: u64, now: f64) {
        if self.tidying.is_some() {
            return;
        }
        let shown = project.clip_at(frame).map(|at| &at.clip.source);
        for (is_copy, most) in [(true, MOST_COPIES), (false, MOST_SOUNDS)] {
            let working = |entry: &&Entry| {
                entry.order.is_copy() == is_copy && matches!(entry.state, State::Working(_))
            };
            let ending = self.ending.iter().filter(|(copy, _)| *copy == is_copy);
            let mut busy = self.entries.iter().filter(working).count() + ending.count();
            while busy < most {
                let mut waiting = self.entries.iter_mut().filter(|entry| {
                    entry.order.is_copy() == is_copy
                        && matches!(entry.state, State::Waiting)
                        && (is_copy || now - entry.since >= PAUSE)
                });
                let Some(first) = waiting.next() else {
                    break;
                };
                let is_shown =
                    |entry: &&mut Entry| shown.is_some_and(|s| is_same(s, entry.order.source()));
                let next = if is_shown(&&mut *first) {
                    first
                } else {
                    waiting.find(is_shown).unwrap_or(first)
                };
                if let Some(maker) = &self.maker {
                    next.begin(maker, &self.wake);
                }
                busy += 1;
            }
        }
        let is_idle = self.ending.is_empty()
            && !self.entries.iter().any(|entry| {
                entry.order.is_copy() && matches!(entry.state, State::Waiting | State::Working(_))
            });
        if self.needs_tidying && is_idle {
            self.needs_tidying = false;
            self.tidy();
        }
    }

    /// Nothing is made meanwhile, so nothing new can be deleted by mistake.
    fn tidy(&mut self) {
        let Some(maker) = self.maker.clone() else {
            return;
        };
        let used: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| match &entry.state {
                State::Ready(Product::Copy(copy)) => Some(copy.path.clone()),
                _ => None,
            })
            .collect();
        let wake = Arc::clone(&self.wake);
        let thread = thread::Builder::new().name("tidy".to_owned());
        let tidying = thread.spawn(move || {
            maker.tidy(&used);
            wake();
        });
        self.tidying = tidying.ok();
    }

    fn entry(&self, source: &Source) -> Option<&Entry> {
        let mut copies = self.entries.iter().filter(|entry| entry.order.is_copy());
        copies.find(|entry| is_same(entry.order.source(), source))
    }

    pub fn copy(&self, source: &Source) -> Copy<'_> {
        self.entry(source)
            .map_or(Copy::Waiting, |entry| match &entry.state {
                State::Waiting | State::Ready(Product::Tape(_)) => Copy::Waiting,
                State::Working(job) => Copy::Working(job.progress.share()),
                State::Ready(Product::Copy(copy)) => Copy::Ready(copy),
                State::Failed(message) => Copy::Failed(message),
            })
    }

    /// The sound of a part, and the frame of the tape it begins with. Until the right tape is
    /// ready it may be one that is only nearly right, as after splitting a clip.
    pub fn tape(&self, part: &Part) -> Option<(&Arc<Tape>, u64)> {
        let wanted = Order::Sound(part.clone());
        let ready = self.entries.iter().filter_map(|entry| match &entry.state {
            State::Ready(Product::Tape(tape)) => Some((&entry.order, tape)),
            _ => None,
        });
        let mut stand_in = None;
        for (order, tape) in ready {
            if order.is(&wanted) {
                return Some((tape, 0));
            }
            stand_in = stand_in.or_else(|| covers(order, &wanted).map(|from| (tape, from)));
        }
        stand_in
    }

    /// A copy turned out to be damaged. It is made again, but only once.
    pub fn complain(&mut self, copy: &Arc<SmallCopy>, message: &str) {
        for entry in &mut self.entries {
            if let State::Ready(Product::Copy(known)) = &entry.state
                && Arc::ptr_eq(known, copy)
            {
                self.version += 1;
                if entry.was_damaged {
                    entry.state = State::Failed(message.to_owned());
                } else {
                    entry.was_damaged = true;
                    entry.damaged = Some(Arc::clone(copy));
                    entry.state = State::Waiting;
                }
                return;
            }
        }
    }

    /// Tries everything again that did not work.
    pub fn retry(&mut self) {
        for entry in &mut self.entries {
            if matches!(entry.state, State::Failed(_)) {
                entry.state = State::Waiting;
            }
        }
    }

    /// What is being made, with its finished share, and how much there is in all. First what is
    /// shown in `frame`.
    pub fn progress(&self, project: &Project, frame: u64) -> Option<(&Source, Option<f32>, usize)> {
        let shown = project.clip_at(frame).map(|at| &at.clip.source);
        let is_open = |entry: &&Entry| {
            entry.order.is_copy() && matches!(entry.state, State::Waiting | State::Working(_))
        };
        let count = self.entries.iter().filter(is_open).count();
        let working = self.entries.iter().filter_map(|entry| match &entry.state {
            State::Working(job) if entry.order.is_copy() => {
                Some((entry.order.source(), job.progress.share(), count))
            }
            _ => None,
        });
        let rank = |(source, ..): &(&Source, _, _)| !shown.is_some_and(|s| is_same(s, source));
        working.min_by_key(rank)
    }

    /// The first thing that did not work, and why. Not if the file is only missing, which the user
    /// is told elsewhere.
    pub fn failure(&self) -> Option<(&Source, &str)> {
        self.entries.iter().find_map(|entry| match &entry.state {
            State::Failed(message) if !entry.was_missing => {
                Some((entry.order.source(), message.as_str()))
            }
            _ => None,
        })
    }

    /// Whether something is going to change soon without the user.
    pub fn is_busy(&self) -> bool {
        self.maker.is_some()
            && self
                .entries
                .iter()
                .any(|entry| matches!(entry.state, State::Waiting | State::Working(_)))
    }

    /// Cancels everything and waits until nothing is left of it.
    pub fn finish(&mut self) {
        let mut threads: Vec<_> = self.ending.drain(..).map(|(_, thread)| thread).collect();
        threads.extend(self.tidying.take());
        for entry in self.entries.drain(..) {
            if let State::Working(job) = entry.state {
                job.cancel.cancel();
                threads.push(job.thread);
            }
        }
        self.maker = None;
        wait_for(threads);
    }
}

impl Drop for Preparations {
    fn drop(&mut self) {
        self.finish();
    }
}

const CRASHED: &str = "Önizleme hazırlanırken beklenmeyen bir hata oldu. Yeniden dene.";

impl Entry {
    fn begin(&mut self, maker: &Arc<dyn Maker>, wake: &Arc<dyn Fn() + Send + Sync>) {
        let cancel = CancelToken::new();
        let progress = Arc::new(Progress::default());
        let (sender, outcome) = mpsc::channel();
        let damaged = self.damaged.take();
        let work = {
            let (maker, wake) = (Arc::clone(maker), Arc::clone(wake));
            let (order, cancel) = (self.order.clone(), cancel.clone());
            let progress = Arc::clone(&progress);
            move || {
                let mut report = |done, total: Option<u64>| {
                    progress.done.store(done, Ordering::Relaxed);
                    progress
                        .total
                        .store(total.unwrap_or_default(), Ordering::Relaxed);
                };
                let made = error_report::catch(|| {
                    if let Some(copy) = damaged {
                        maker.discard(&copy);
                    }
                    maker.make(&order, &cancel, &mut report)
                });
                // Nobody listens any more if it was cancelled.
                let _ = sender.send(made.unwrap_or_else(|_| Err(CRASHED.to_owned())));
                wake();
            }
        };
        let thread = thread::Builder::new().name("preparation".to_owned());
        self.state = match thread.spawn(work) {
            Ok(thread) => State::Working(Job {
                cancel,
                progress,
                outcome,
                thread,
            }),
            Err(_) => State::Failed(CRASHED.to_owned()),
        };
    }
}

/// Source of a planned sound.
pub fn source_of(sound: &PlannedSound) -> Source {
    match sound.origin {
        SoundOrigin::Clip(clip) => clip.source.clone(),
        SoundOrigin::Layer(layer) => Source::Video {
            path: layer.path.clone(),
        },
    }
}

/// The tape that a planned sound needs, if its copy is not enough.
pub fn part_of(sound: &PlannedSound) -> Option<Part> {
    let is_muted = matches!(sound.origin, SoundOrigin::Clip(clip) if clip.muted);
    (sound.speed != 100 && !is_muted).then(|| Part {
        source: source_of(sound),
        from: sound.from,
        frames: sound.length / SAMPLES_PER_FRAME as u64,
        speed: sound.speed,
    })
}

fn orders(project: &Project) -> Vec<Order> {
    let sounds = sounds(project);
    let copies = sounds.iter().map(|sound| Order::Copy(source_of(sound)));
    let tapes = sounds.iter().filter_map(part_of).map(Order::Sound);
    copies.chain(tapes).collect()
}

/// Whether the first sound contains the beginning of the second. Then this is the frame there.
fn covers(ready: &Order, wanted: &Order) -> Option<u64> {
    let (Order::Sound(ready), Order::Sound(wanted)) = (ready, wanted) else {
        return None;
    };
    let from = u64::from(wanted.from.checked_sub(ready.from)?) * 100 / u64::from(ready.speed);
    let fits = ready.speed == wanted.speed
        && from < ready.frames
        && is_same(&ready.source, &wanted.source);
    fits.then_some(from)
}

#[cfg(test)]
pub mod tests {
    use std::{sync::Mutex, time::Duration};

    use sekans_project::{SoundKind, SoundLayer};

    use super::*;
    use crate::{
        editor::pictures::tests::copy, settings::store::tests::TestFolder, sound::Recorder,
    };

    /// Works on every order until it is released, and writes down what happens.
    #[derive(Default)]
    pub struct FakeMaker {
        released: Mutex<Vec<String>>,
        log: Mutex<Vec<String>>,
        pub tidied: Mutex<Vec<Vec<PathBuf>>>,
        folder: Mutex<Option<TestFolder>>,
    }

    pub fn name(order: &Order) -> String {
        match order {
            Order::Copy(Source::Video { path }) => path.clone(),
            Order::Copy(Source::Simulation(config)) => format!("oyun {}", config.seed),
            Order::Sound(part) => format!("{}+{} %{}", part.from, part.frames, part.speed),
        }
    }

    impl FakeMaker {
        /// "!" in front makes it fail.
        pub fn release(&self, name: &str) {
            self.released.lock().unwrap().push(name.to_owned());
        }

        /// What happened since the last call.
        pub fn log(&self) -> Vec<String> {
            let mut log = std::mem::take(&mut *self.log.lock().unwrap());
            log.sort();
            log
        }

        fn note(&self, text: String) {
            self.log.lock().unwrap().push(text);
        }
    }

    impl Maker for FakeMaker {
        fn make(
            &self,
            order: &Order,
            cancel: &CancelToken,
            report: Report,
        ) -> Result<Product, String> {
            let name = name(order);
            self.note(name.clone());
            report(50, Some(200));
            loop {
                let is_released = |name: &str| {
                    let released = self.released.lock().unwrap();
                    released.iter().any(|other| other == name)
                };
                if cancel.is_cancelled() {
                    // Cleaning up takes a moment.
                    thread::sleep(Duration::from_millis(20));
                    self.note(format!("iptal {name}"));
                    return Err("iptal".to_owned());
                }
                if is_released(&format!("!{name}")) {
                    return Err(format!("{name} olmadı"));
                }
                if is_released(&name) {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            Ok(if order.is_copy() {
                Product::Copy(copy(&name))
            } else {
                let mut folder = self.folder.lock().unwrap();
                let folder = folder.get_or_insert_with(TestFolder::new);
                let tape = Recorder::start(&folder.0).unwrap().finish().unwrap();
                Product::Tape(Arc::new(tape))
            })
        }

        fn discard(&self, copy: &SmallCopy) {
            self.note(format!("sil {}", copy.path.display()));
        }

        fn tidy(&self, used: &[PathBuf]) {
            self.tidied.lock().unwrap().push(used.to_owned());
        }
    }

    fn video(path: &str) -> Source {
        Source::Video {
            path: path.to_owned(),
        }
    }

    /// Clips of 100 frames each.
    fn project(paths: &[&str]) -> Project {
        let mut project = Project::new("");
        for path in paths {
            let end = project.clips().len();
            project.add_clip(end, video(path), 100).unwrap();
        }
        project
    }

    struct Desk {
        maker: Arc<FakeMaker>,
        preparations: Preparations,
        project: Project,
        revision: u64,
        frame: u64,
        missing: BTreeSet<String>,
        now: f64,
    }

    impl Desk {
        fn new(project: Project, frame: u64) -> Self {
            let maker = Arc::new(FakeMaker::default());
            let mut desk = Self {
                preparations: Preparations::new(maker.clone(), || {}),
                maker,
                project,
                revision: 0,
                frame,
                missing: BTreeSet::new(),
                now: 0.0,
            };
            desk.update();
            desk
        }

        fn update(&mut self) {
            self.preparations.update(
                &self.project,
                self.revision,
                self.frame,
                &self.missing,
                self.now,
            );
        }

        fn change(&mut self, change: impl FnOnce(&mut Project)) {
            change(&mut self.project);
            self.revision += 1;
            self.update();
        }

        /// Goes on until this is true.
        fn until(&mut self, is_done: impl Fn(&Self) -> bool) {
            for _ in 0..10_000 {
                self.update();
                if is_done(self) {
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
            panic!("never");
        }

        /// Waits for exactly these entries in the log.
        fn expect(&mut self, wanted: &[&str]) {
            let mut log = Vec::new();
            for _ in 0..10_000 {
                self.update();
                log.extend(self.maker.log());
                if log.len() >= wanted.len() {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            log.sort();
            assert_eq!(log, wanted);
        }

        fn is_ready(&self, path: &str) -> bool {
            matches!(self.preparations.copy(&video(path)), Copy::Ready(_))
        }
    }

    #[test]
    fn the_shown_source_comes_first_and_each_only_once() {
        let mut project = project(&["a", "b", "c", "a", "d", "d"]);
        let sound = SoundLayer::new(SoundKind::Music, "b", 50, 0);
        project.add_sound(sound).unwrap();
        // The playhead is on "d".
        let mut desk = Desk::new(project, 450);
        desk.expect(&["a", "d"]);
        assert_eq!(desk.preparations.copy(&video("b")), Copy::Waiting);
        let shown = desk.preparations.progress(&desk.project, 450).unwrap();
        assert_eq!(shown, (&video("d"), Some(0.25), 4));
        desk.frame = 250;
        desk.maker.release("a");
        desk.expect(&["c"]);
        assert!(desk.is_ready("a") && !desk.is_ready("d"));
        for name in ["b", "c", "d"] {
            desk.maker.release(name);
        }
        desk.expect(&["b"]);
        desk.until(|desk| !desk.preparations.is_busy());
        // Old copies go once everything is there; none that is used.
        desk.until(|desk| !desk.maker.tidied.lock().unwrap().is_empty());
        let mut used = desk.maker.tidied.lock().unwrap()[0].clone();
        used.sort();
        assert_eq!(used, ["a", "b", "c", "d"].map(PathBuf::from));
        let version = desk.preparations.version();
        desk.update();
        assert_eq!(desk.preparations.version(), version);
        assert!(desk.maker.log().is_empty());
    }

    #[test]
    fn what_leaves_the_project_is_cancelled_and_frees_its_place_afterwards() {
        let mut desk = Desk::new(project(&["a", "b", "c"]), 0);
        desk.expect(&["a", "b"]);
        let first = desk.project.clips()[0].id;
        desk.change(|project| project.remove_clip(first).unwrap());
        assert!(desk.maker.log().is_empty(), "never three at once");
        desk.expect(&["c", "iptal a"]);
        desk.preparations.finish();
        assert_eq!(
            desk.maker.log(),
            ["iptal b", "iptal c"],
            "it was waited for"
        );
    }

    #[test]
    fn a_failure_is_told_and_tried_again_only_on_request() {
        let mut desk = Desk::new(project(&["a"]), 0);
        desk.maker.release("!a");
        desk.until(|desk| desk.preparations.failure().is_some());
        assert_eq!(
            desk.preparations.copy(&video("a")),
            Copy::Failed("a olmadı")
        );
        desk.maker.log();
        desk.change(|project| project.name = "b".to_owned());
        desk.update();
        assert!(desk.maker.log().is_empty() && !desk.preparations.is_busy());
        desk.preparations.retry();
        desk.expect(&["a"]);
        desk.until(|desk| desk.preparations.failure().is_some());

        // The same when the file is back.
        desk.missing.insert("a".to_owned());
        desk.update();
        assert!(desk.preparations.failure().is_none(), "told elsewhere");
        desk.missing.clear();
        desk.expect(&["a"]);
    }

    #[test]
    fn a_damaged_copy_is_made_again_once() {
        let mut desk = Desk::new(project(&["a"]), 0);
        desk.maker.release("a");
        for wanted in [vec!["a"], vec!["a", "sil a"]] {
            desk.expect(&wanted);
            desk.until(|desk| desk.is_ready("a"));
            let Copy::Ready(copy) = desk.preparations.copy(&video("a")) else {
                panic!();
            };
            let copy = Arc::clone(copy);
            desk.preparations.complain(&copy, "bozuk");
            // Whoever is late with the same complaint changes nothing.
            desk.preparations.complain(&copy, "bozuk");
        }
        assert_eq!(desk.preparations.copy(&video("a")), Copy::Failed("bozuk"));
    }

    #[test]
    fn sounds_at_another_speed_wait_until_the_slider_rests() {
        let mut desk = Desk::new(project(&["a", "a"]), 0);
        desk.expect(&["a"]);
        let id = desk.project.clips()[1].id;
        for speed in [90, 80, 70, 60, 50] {
            desk.now += 0.1;
            desk.change(|project| project.set_clip_speed(id, speed).unwrap());
        }
        desk.now += 0.2;
        desk.update();
        assert!(desk.maker.log().is_empty());
        desk.now += 0.2;
        desk.maker.release("0+200 %50");
        desk.expect(&["0+200 %50"]);
        let part = |from, frames| Part {
            source: video("a"),
            from,
            frames,
            speed: 50,
        };
        desk.until(|desk| desk.preparations.tape(&part(0, 200)).is_some());

        // Other clips do not matter, and the copy is not made again.
        let first = desk.project.clips()[0].id;
        desk.change(|project| project.remove_clip(first).unwrap());
        assert_eq!(desk.preparations.tape(&part(0, 200)).unwrap().1, 0);
        // The parts of a split clip use the old sound until theirs are there.
        desk.change(|project| {
            project.split_clip(80).unwrap();
        });
        assert_eq!(desk.preparations.tape(&part(40, 120)).unwrap().1, 80);
        assert_eq!(desk.preparations.tape(&part(0, 80)).unwrap().1, 0);
        desk.now += 1.0;
        desk.maker.release("0+80 %50");
        desk.maker.release("40+120 %50");
        desk.expect(&["0+80 %50", "40+120 %50"]);
        desk.until(|desk| {
            let tape = desk.preparations.tape(&part(40, 120));
            tape.is_some_and(|(_, from)| from == 0)
        });

        // Nobody needs the sound of a muted clip.
        desk.now += 1.0;
        let clips: Vec<_> = desk.project.clips().iter().map(|clip| clip.id).collect();
        for id in clips {
            desk.change(|project| {
                project.set_clip_speed(id, 25).unwrap();
                project.set_clip_muted(id, true).unwrap();
            });
        }
        desk.now += 1.0;
        desk.update();
        assert!(desk.maker.log().is_empty());
    }
}
