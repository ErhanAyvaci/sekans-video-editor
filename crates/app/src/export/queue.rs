//! The videos that are made one after the other, and what became of them.
//!
//! The list always has the same order: what is over, the video that is being made, what waits.

use std::collections::HashSet;

use sekans_config::ProjectConfig;

use super::{
    content::Content,
    job::{Failure, Outcome, Problem, Video},
    strip::Trouble,
};
use crate::settings::random::Rng;

/// Most videos in the list, the finished ones included.
pub const MOST: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Fate {
    Waiting,
    Running,
    Done(Video),
    Failed(Problem),
    Cancelled,
}

#[derive(Debug)]
pub struct Entry {
    pub id: u64,
    pub content: Content,
    pub fate: Fate,
}

#[derive(Default)]
pub struct Queue {
    entries: Vec<Entry>,
    last_id: u64,
    is_paused: bool,
    /// Why it stopped by itself: every other video would have failed as well.
    pub trouble: Option<Trouble>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub all: usize,
    pub waiting: usize,
    pub done: usize,
    pub failed: usize,
    pub cancelled: usize,
}

impl Queue {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// How many more fit.
    pub fn room(&self) -> usize {
        MOST.saturating_sub(self.entries.len())
    }

    pub fn count(&self) -> Count {
        let mut count = Count {
            all: self.entries.len(),
            ..Default::default()
        };
        for entry in &self.entries {
            match entry.fate {
                Fate::Waiting => count.waiting += 1,
                Fate::Running => {}
                Fate::Done(_) => count.done += 1,
                Fate::Failed(_) => count.failed += 1,
                Fate::Cancelled => count.cancelled += 1,
            }
        }
        count
    }

    /// Adds as many as fit and returns how many that were.
    pub fn add(&mut self, contents: impl IntoIterator<Item = Content>) -> usize {
        let before = self.entries.len();
        for content in contents.into_iter().take(self.room()) {
            let entry = self.entry(content, Fate::Waiting);
            self.entries.push(entry);
        }
        self.entries.len() - before
    }

    /// Takes in a video that is made right now, although it did not wait here. Returns its number.
    pub fn join(&mut self, content: Content) -> u64 {
        let entry = self.entry(content, Fate::Running);
        let id = entry.id;
        self.entries.insert(self.first_waiting(), entry);
        id
    }

    fn entry(&mut self, content: Content, fate: Fate) -> Entry {
        self.last_id += 1;
        Entry {
            id: self.last_id,
            content,
            fate,
        }
    }

    fn first_waiting(&self) -> usize {
        let mut fates = self.entries.iter().map(|entry| &entry.fate);
        fates
            .position(|fate| *fate == Fate::Waiting)
            .unwrap_or(self.entries.len())
    }

    /// The video whose turn it is. Only call it while none is being made.
    pub fn next(&mut self) -> Option<(u64, Content)> {
        if self.is_paused {
            return None;
        }
        let index = self.first_waiting();
        let entry = self.entries.get_mut(index)?;
        entry.fate = Fate::Running;
        Some((entry.id, entry.content.clone()))
    }

    /// Writes down what became of the video that was made. If every other one would fail for the
    /// same reason, it waits again, and so do the others.
    pub fn finish(&mut self, id: u64, outcome: Outcome) {
        let fate = match outcome {
            Ok(video) => Fate::Done(video),
            Err(Failure::Cancelled) => Fate::Cancelled,
            Err(Failure::Problem(problem)) if problem.is_shared => {
                self.is_paused = true;
                self.trouble = Some(Trouble::new(problem));
                Fate::Waiting
            }
            Err(Failure::Problem(problem)) => Fate::Failed(problem),
        };
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.fate = fate;
        }
        self.settle();
    }

    /// The video that is being made is not touched.
    pub fn pause(&mut self) {
        self.is_paused = true;
        self.settle();
    }

    pub fn resume(&mut self) {
        self.is_paused = false;
        self.trouble = None;
    }

    /// There is nothing to hold back once nothing waits, and what comes later starts as usual.
    fn settle(&mut self) {
        if self.first_waiting() == self.entries.len() {
            self.resume();
        }
    }

    /// Moves a waiting video one place up or down among the others that wait.
    pub fn shift(&mut self, id: u64, is_up: bool) {
        let first = self.first_waiting();
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        let other = if is_up {
            index.wrapping_sub(1)
        } else {
            index + 1
        };
        if index >= first && (first..self.entries.len()).contains(&other) {
            self.entries.swap(index, other);
        }
    }

    /// Removes a video that is not being made right now.
    pub fn remove(&mut self, id: u64) {
        self.keep(|entry| entry.id != id);
    }

    pub fn remove_waiting(&mut self) {
        self.keep(|entry| entry.fate != Fate::Waiting);
    }

    pub fn remove_done(&mut self) {
        self.keep(|entry| !matches!(entry.fate, Fate::Done(_)));
    }

    pub fn clear(&mut self) {
        self.keep(|_| false);
    }

    fn keep(&mut self, is_kept: impl Fn(&Entry) -> bool) {
        self.entries
            .retain(|entry| entry.fate == Fate::Running || is_kept(entry));
        self.settle();
    }

    /// Lets a video that failed or was cancelled wait again. It is the next one.
    pub fn retry(&mut self, id: u64) {
        let is_it = |entry: &Entry| {
            entry.id == id && matches!(entry.fate, Fate::Failed(_) | Fate::Cancelled)
        };
        if let Some(index) = self.entries.iter().position(is_it) {
            let mut entry = self.entries.remove(index);
            entry.fate = Fate::Waiting;
            self.entries.insert(self.first_waiting(), entry);
        }
    }

    /// The same game with lucky numbers that neither it nor the list has yet.
    pub fn variants(&self, config: &ProjectConfig, count: usize, rng: &mut Rng) -> Vec<Content> {
        let mut taken: HashSet<u64> = self
            .entries
            .iter()
            .filter_map(|entry| match &entry.content {
                Content::Game(config) => Some(config.seed),
                Content::Project(_) => None,
            })
            .collect();
        taken.insert(config.seed);
        let mut variants = Vec::new();
        while variants.len() < count {
            let seed = rng.seed();
            if taken.insert(seed) {
                let mut config = config.clone();
                config.seed = seed;
                variants.push(Content::Game(Box::new(config)));
            }
        }
        variants
    }
}

impl Count {
    pub fn is_over(self) -> bool {
        self.all == self.done + self.failed + self.cancelled
    }

    /// What became of the videos so far.
    pub fn summary(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut add = |number: usize, what: &str| {
            if number > 0 {
                parts.push(match parts.len() {
                    0 => format!("{number} video {what}"),
                    _ => format!("{} {what}", of_them(number)),
                });
            }
        };
        add(self.done, "hazır");
        add(self.failed, "üretilemedi");
        add(self.cancelled, "iptal edildi");
        parts.join(", ")
    }
}

/// "3'ü": three of them. The ending follows the last word of the number when it is spoken.
fn of_them(number: usize) -> String {
    let ending = match (number % 100, number % 10) {
        (0, _) => "ü",
        (10 | 30, _) => "u",
        (20 | 50, _) => "si",
        (40 | 60 | 90, _) => "ı",
        (70 | 80, _) => "i",
        (_, 1 | 5 | 8) => "i",
        (_, 2 | 7) => "si",
        (_, 3 | 4) => "ü",
        (_, 6) => "sı",
        _ => "u",
    };
    format!("{number}'{ending}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::tests::{problem, video};

    fn game(seed: u64) -> Content {
        Content::Game(Box::new(ProjectConfig {
            seed,
            ..Default::default()
        }))
    }

    fn seeds(queue: &Queue) -> Vec<u64> {
        let entries = queue.entries().iter();
        entries
            .map(|entry| match &entry.content {
                Content::Game(config) => config.seed,
                Content::Project(_) => 0,
            })
            .collect()
    }

    fn filled(count: u64) -> Queue {
        let mut queue = Queue::default();
        queue.add((1..=count).map(game));
        queue
    }

    #[test]
    fn only_waiting_videos_are_moved_and_removed() {
        let mut queue = filled(5);
        let (first, _) = queue.next().unwrap();
        queue.finish(first, Ok(video()));
        let (running, content) = queue.next().unwrap();
        assert_eq!(content, game(2));
        let id = |queue: &Queue, index: usize| queue.entries()[index].id;

        // 3 is the first one that waits, 5 the last.
        queue.shift(id(&queue, 2), true);
        queue.shift(id(&queue, 4), false);
        queue.shift(running, false);
        queue.shift(first, false);
        assert_eq!(seeds(&queue), [1, 2, 3, 4, 5]);
        queue.shift(id(&queue, 4), true);
        queue.shift(id(&queue, 2), false);
        assert_eq!(seeds(&queue), [1, 2, 5, 3, 4]);

        queue.remove(running);
        queue.remove(id(&queue, 3));
        assert_eq!(seeds(&queue), [1, 2, 5, 4]);
        queue.remove_done();
        queue.remove_waiting();
        assert_eq!(seeds(&queue), [2]);
        queue.clear();
        assert_eq!(seeds(&queue), [2], "it is still being made");
        queue.finish(running, Err(Failure::Cancelled));
        queue.clear();
        assert!(queue.is_empty());
    }

    #[test]
    fn what_is_tried_again_comes_next() {
        let mut queue = filled(4);
        let (first, _) = queue.next().unwrap();
        queue.finish(first, Err(problem("Bozuk")));
        queue.next().unwrap();
        queue.retry(first);
        assert_eq!(seeds(&queue), [2, 1, 3, 4]);
        assert_eq!(queue.entries()[1].fate, Fate::Waiting);
        // Only what failed or was cancelled.
        queue.retry(queue.entries()[3].id);
        assert_eq!(seeds(&queue), [2, 1, 3, 4]);
    }

    #[test]
    fn a_pause_ends_when_nothing_waits() {
        let mut queue = filled(2);
        let (first, _) = queue.next().unwrap();
        queue.pause();
        queue.finish(first, Ok(video()));
        assert!(queue.is_paused() && queue.next().is_none());
        queue.remove_waiting();
        assert!(!queue.is_paused());
        queue.add([game(9)]);
        assert_eq!(queue.next().unwrap().1, game(9));
        queue.pause();
        assert!(!queue.is_paused(), "nothing to hold back");
    }

    #[test]
    fn the_list_has_an_end() {
        let mut queue = filled(MOST as u64 - 3);
        assert_eq!(queue.add((0..10).map(game)), 3);
        assert_eq!((queue.room(), queue.entries().len()), (0, MOST));
        assert_eq!(queue.add([game(1)]), 0);
    }

    #[test]
    fn every_variant_has_a_number_of_its_own() {
        let config = ProjectConfig::default();
        let mut queue = Queue::default();
        let mut rng = Rng::new(5);
        for _ in 0..3 {
            // The same generator from the start would give the same numbers again.
            let variants = queue.variants(&config, 10, &mut Rng::new(5));
            assert_eq!(queue.add(variants), 10);
        }
        let variants = queue.variants(&config, 5, &mut rng);
        assert_eq!(queue.add(variants), 5);
        let all: HashSet<u64> = seeds(&queue).into_iter().collect();
        assert_eq!(all.len(), 35);
        assert!(!all.contains(&config.seed));
        for entry in queue.entries() {
            let Content::Game(variant) = &entry.content else {
                panic!("no game");
            };
            let mut same = variant.clone();
            same.seed = config.seed;
            assert_eq!(*same, config);
        }
    }

    #[test]
    fn the_summary_counts_in_turkish() {
        let count = |done, failed, cancelled| {
            let all = done + failed + cancelled;
            Count {
                all,
                waiting: 0,
                done,
                failed,
                cancelled,
            }
        };
        for (count, text) in [
            (count(10, 0, 0), "10 video hazır"),
            (count(9, 1, 0), "9 video hazır, 1'i üretilemedi"),
            (
                count(5, 3, 2),
                "5 video hazır, 3'ü üretilemedi, 2'si iptal edildi",
            ),
            (count(0, 4, 0), "4 video üretilemedi"),
            (count(0, 1, 6), "1 video üretilemedi, 6'sı iptal edildi"),
        ] {
            assert!(count.is_over());
            assert_eq!(count.summary(), text);
        }
        let endings = [
            (9, "9'u"),
            (10, "10'u"),
            (20, "20'si"),
            (31, "31'i"),
            (40, "40'ı"),
            (70, "70'i"),
            (100, "100'ü"),
            (106, "106'sı"),
        ];
        for (number, text) in endings {
            assert_eq!(of_them(number), text);
        }
    }
}
