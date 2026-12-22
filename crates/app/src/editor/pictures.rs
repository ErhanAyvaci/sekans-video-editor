//! Reads the pictures of the small copies ahead of time, on threads of their own.

use std::{
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
};

use sekans_export::media::Proxy;

use super::workshop::SmallCopy;
use crate::threads::wait_for;

/// Large pictures take one thread nearly as long as they are shown.
const THREADS: usize = 2;
/// Files that a thread keeps open.
const MOST_OPEN: usize = 4;
/// Used memory that is kept for the next pictures.
const MOST_SPARE: usize = 4;

/// One picture of a copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub copy: Arc<SmallCopy>,
    pub frame: u32,
}

/// Tightly packed RGBA rows.
#[derive(Debug, Default)]
pub struct Picture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// An open copy. The errors are messages in Turkish.
pub trait Frames {
    fn read(&mut self, frame: u32, picture: &mut Picture) -> Result<(), String>;
}

impl Frames for Proxy {
    fn read(&mut self, frame: u32, picture: &mut Picture) -> Result<(), String> {
        (picture.width, picture.height) = self.size();
        self.read_frame(frame.into(), &mut picture.pixels)
            .map_err(|error| error.to_string())
    }
}

type Open = dyn Fn(&Path) -> Result<Box<dyn Frames>, String> + Send + Sync;

type Outcome = Result<Arc<Picture>, String>;

#[derive(Default)]
struct Table {
    /// The first one is needed now, the others soon.
    wanted: Vec<Place>,
    /// In the hands of a thread.
    taken: Vec<Place>,
    done: Vec<(Place, Outcome)>,
    spare: Vec<Vec<u8>>,
    is_over: bool,
}

struct Shared {
    table: Mutex<Table>,
    changed: Condvar,
    open: Box<Open>,
    wake: Box<dyn Fn() + Send + Sync>,
}

pub struct Pictures {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pictures {
    /// `wake` is called when the picture is there that is needed now.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let open = |path: &Path| match Proxy::open(path) {
            Ok(proxy) => Ok(Box::new(proxy) as Box<dyn Frames>),
            Err(error) => Err(error.to_string()),
        };
        Self::with(open, wake)
    }

    fn with(
        open: impl Fn(&Path) -> Result<Box<dyn Frames>, String> + Send + Sync + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            table: Mutex::default(),
            changed: Condvar::new(),
            open: Box::new(open),
            wake: Box::new(wake),
        });
        // Without any thread the pictures stay away.
        let threads = (0..THREADS).filter_map(|_| {
            let shared = Arc::clone(&shared);
            let thread = thread::Builder::new().name("pictures".to_owned());
            thread.spawn(move || shared.work()).ok()
        });
        Self {
            threads: threads.collect(),
            shared,
        }
    }

    /// Replaces what is needed; the first one most urgently. All others are forgotten.
    pub fn want(&self, places: Vec<Place>) {
        let mut table = self.shared.lock();
        if table.wanted == places {
            return;
        }
        let done = std::mem::take(&mut table.done);
        for (place, outcome) in done {
            if places.contains(&place) {
                table.done.push((place, outcome));
            } else if let Ok(picture) = outcome {
                table.keep(picture);
            }
        }
        table.wanted = places;
        drop(table);
        self.shared.changed.notify_all();
    }

    /// Returns at once: `None` if the picture is not there yet.
    pub fn get(&self, place: &Place) -> Option<Outcome> {
        let table = self.shared.lock();
        let mut done = table.done.iter();
        done.find(|(other, _)| other == place)
            .map(|(_, outcome)| outcome.clone())
    }

    /// No further picture comes. Waits until the last one is read.
    pub fn finish(&mut self) {
        self.shared.lock().is_over = true;
        self.shared.changed.notify_all();
        wait_for(self.threads.drain(..));
    }

    /// Takes a picture back whose memory can be used again.
    pub fn give_back(&self, picture: Arc<Picture>) {
        self.shared.lock().keep(picture);
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Table {
    fn keep(&mut self, picture: Arc<Picture>) {
        if self.spare.len() < MOST_SPARE
            && let Some(picture) = Arc::into_inner(picture)
        {
            self.spare.push(picture.pixels);
        }
    }

    fn next(&self) -> Option<Place> {
        let is_new = |place: &&Place| {
            !self.taken.contains(place) && !self.done.iter().any(|(done, _)| done == *place)
        };
        self.wanted.iter().find(is_new).cloned()
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        // The last used one is at the end.
        let mut open: Vec<(Arc<SmallCopy>, Box<dyn Frames>)> = Vec::new();
        let mut table = self.lock();
        while !table.is_over {
            let Some(place) = table.next() else {
                let waited = self.changed.wait(table);
                table = waited.unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            table.taken.push(place.clone());
            let mut picture = Picture {
                pixels: table.spare.pop().unwrap_or_default(),
                ..Picture::default()
            };
            drop(table);

            let read = self.read(&mut open, &place, &mut picture);
            table = self.lock();
            table.taken.retain(|other| *other != place);
            // Too late for one that nobody wants any more.
            if table.wanted.contains(&place) {
                let is_urgent = table.wanted.first() == Some(&place);
                table.done.push((place, read.map(|()| Arc::new(picture))));
                if is_urgent {
                    drop(table);
                    (self.wake)();
                    table = self.lock();
                }
            } else {
                table.keep(Arc::new(picture));
            }
        }
    }

    fn read(
        &self,
        open: &mut Vec<(Arc<SmallCopy>, Box<dyn Frames>)>,
        place: &Place,
        picture: &mut Picture,
    ) -> Result<(), String> {
        let known = open.iter().position(|(copy, _)| *copy == place.copy);
        let mut file = match known {
            Some(index) => open.remove(index),
            None => (Arc::clone(&place.copy), (self.open)(&place.copy.path)?),
        };
        file.1.read(place.frame, picture)?;
        if open.len() == MOST_OPEN {
            open.remove(0);
        }
        open.push(file);
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicBool, AtomicU32, Ordering},
        time::Duration,
    };

    use super::*;

    pub fn copy(name: &str) -> Arc<SmallCopy> {
        Arc::new(SmallCopy {
            path: PathBuf::from(name),
            has_pictures: true,
            has_sound: true,
        })
    }

    /// Every picture is one pixel that holds its number. Those of `bad` cannot be read.
    struct Numbers(bool);

    impl Frames for Numbers {
        fn read(&mut self, frame: u32, picture: &mut Picture) -> Result<(), String> {
            if self.0 {
                return Err("bozuk".to_owned());
            }
            picture.pixels = frame.to_le_bytes().to_vec();
            (picture.width, picture.height) = (1, 1);
            Ok(())
        }
    }

    pub fn numbers() -> Pictures {
        Pictures::with(
            |path| Ok(Box::new(Numbers(path == Path::new("bad")))),
            || {},
        )
    }

    pub fn number(picture: &Picture) -> u32 {
        u32::from_le_bytes(picture.pixels[..4].try_into().unwrap())
    }

    fn wait(pictures: &Pictures, place: &Place) -> Outcome {
        for _ in 0..10_000 {
            if let Some(outcome) = pictures.get(place) {
                return outcome;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("no picture");
    }

    #[test]
    fn what_is_wanted_comes_and_everything_else_is_forgotten() {
        let pictures = numbers();
        let (a, b) = (copy("a"), copy("b"));
        let at = |copy: &Arc<SmallCopy>, frame| Place {
            copy: Arc::clone(copy),
            frame,
        };
        pictures.want((0..8).map(|n| at(&a, n)).collect());
        for n in 0..8 {
            assert_eq!(number(&wait(&pictures, &at(&a, n)).unwrap()), n);
        }
        pictures.want(vec![at(&a, 7), at(&b, 7), at(&copy("bad"), 0)]);
        assert!(pictures.get(&at(&a, 7)).is_some(), "it was there already");
        assert!(pictures.get(&at(&a, 6)).is_none());
        assert_eq!(number(&wait(&pictures, &at(&b, 7)).unwrap()), 7);
        let bad = pictures.shared.lock().wanted[2].clone();
        assert_eq!(wait(&pictures, &bad).unwrap_err(), "bozuk");
    }

    /// A reader that is held up until the test lets it go, and counts what it read.
    struct Slow(Arc<(AtomicBool, Mutex<Vec<u32>>)>);

    impl Frames for Slow {
        fn read(&mut self, frame: u32, picture: &mut Picture) -> Result<(), String> {
            self.0.1.lock().unwrap().push(frame);
            while !self.0.0.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(1));
            }
            Numbers(false).read(frame, picture)
        }
    }

    #[test]
    fn after_a_jump_only_the_new_place_is_read() {
        let state = Arc::new((AtomicBool::new(false), Mutex::new(Vec::new())));
        let wakes = Arc::new(AtomicU32::new(0));
        let (slow, count) = (Arc::clone(&state), Arc::clone(&wakes));
        let pictures = Pictures::with(
            move |_| Ok(Box::new(Slow(Arc::clone(&slow)))),
            move || {
                count.fetch_add(1, Ordering::SeqCst);
            },
        );
        let copy = copy("a");
        let from = |start: u32| -> Vec<_> {
            let copy = |frame| Place {
                copy: Arc::clone(&copy),
                frame,
            };
            (start..start + 4).map(copy).collect()
        };
        pictures.want(from(100));
        while state.1.lock().unwrap().len() < THREADS {
            thread::sleep(Duration::from_millis(1));
        }
        for start in [200, 300, 400] {
            pictures.want(from(start));
        }
        state.0.store(true, Ordering::SeqCst);
        for place in from(400) {
            assert_eq!(number(&wait(&pictures, &place).unwrap()), place.frame);
        }
        let mut read = state.1.lock().unwrap().clone();
        read.sort_unstable();
        // Two were on their way already; the places in between were never read.
        assert_eq!(read, [100, 101, 400, 401, 402, 403]);
        assert!(pictures.get(&from(100)[0]).is_none());
        assert_eq!(
            wakes.load(Ordering::SeqCst),
            1,
            "only for what is needed now"
        );
    }
}
