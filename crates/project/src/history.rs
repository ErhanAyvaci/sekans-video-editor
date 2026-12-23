use std::collections::VecDeque;

use crate::{Problem, Project, limits};

/// A project with undo and redo. Every step is a copy of the project, which is small because
/// simulation settings are shared.
#[derive(Debug, Clone)]
pub struct History {
    current: Project,
    undo: VecDeque<Project>,
    redo: Vec<Project>,
    limit: usize,
    /// Key of the last edit, as long as the next one may join it.
    drag: Option<String>,
    /// Undoing must not free ids: the next item would get the id of a different one.
    next_id: u64,
}

impl History {
    pub fn new(project: Project) -> Self {
        Self {
            next_id: project.next_id,
            current: project,
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit: limits::UNDO_STEPS,
            drag: None,
        }
    }

    pub fn project(&self) -> &Project {
        &self.current
    }

    /// Applies one or more changes as a single step. If `change` fails, nothing happens at all. A
    /// change without effect makes no step.
    pub fn edit<T>(
        &mut self,
        change: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        self.apply(None, change)
    }

    /// Like [`edit`](Self::edit), but joins the step before if that has the same `key`. For
    /// dragging: the key names the item and what is changed, such as `"clip 3 speed"`.
    pub fn drag<T>(
        &mut self,
        key: &str,
        change: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        self.apply(Some(key), change)
    }

    /// The mouse was released: the next drag is a step of its own, even with the same key.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns whether there was a step to undo.
    pub fn undo(&mut self) -> bool {
        self.drag = None;
        let Some(before) = self.undo.pop_back() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.current, before));
        true
    }

    /// Returns whether there was a step to redo.
    pub fn redo(&mut self) -> bool {
        self.drag = None;
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push_back(std::mem::replace(&mut self.current, after));
        true
    }

    fn apply<T>(
        &mut self,
        key: Option<&str>,
        change: impl FnOnce(&mut Project) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let mut next = self.current.clone();
        next.next_id = self.next_id;
        let result = change(&mut next)?;
        if next.next_id == self.next_id {
            // No new item, so this is no difference.
            next.next_id = self.current.next_id;
        }
        self.next_id = self.next_id.max(next.next_id);
        if next == self.current {
            return Ok(result);
        }
        let before = std::mem::replace(&mut self.current, next);
        if key.is_none() || self.drag.as_deref() != key {
            self.undo.push_back(before);
            if self.undo.len() > self.limit {
                self.undo.pop_front();
            }
        }
        self.redo.clear();
        self.drag = key.map(str::to_owned);
        Ok(result)
    }

    #[cfg(test)]
    pub(crate) fn without_limit(project: Project) -> Self {
        Self {
            limit: usize::MAX,
            ..Self::new(project)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Source, TextLayer};

    fn history() -> History {
        let mut project = Project::new("Deneme");
        let source = Source::Video { path: "a".into() };
        project.add_clip(0, source, 100).unwrap();
        History::new(project)
    }

    fn steps(history: &History) -> usize {
        history.undo.len()
    }

    #[test]
    fn undo_and_redo_restore_the_exact_project() {
        let mut history = history();
        let first = history.project().clone();
        history.edit(|p| p.split_clip(50)).unwrap();
        history
            .edit(|p| {
                p.name = "Yeni".to_owned();
                Ok(())
            })
            .unwrap();
        let last = history.project().clone();
        assert!(history.undo() && history.undo());
        assert_eq!(*history.project(), first);
        assert!(!history.can_undo() && !history.undo());
        assert!(history.redo() && history.redo());
        assert_eq!(*history.project(), last);
        assert!(!history.can_redo() && !history.redo());
    }

    #[test]
    fn a_new_edit_drops_the_undone_ones() {
        let mut history = history();
        history.edit(|p| p.set_clip_speed(1, 50)).unwrap();
        history.undo();
        history.edit(|p| p.set_clip_speed(1, 100)).unwrap();
        assert!(history.can_redo(), "nothing changed");
        history.edit(|p| p.set_clip_speed(1, 200)).unwrap();
        assert!(!history.can_redo());
    }

    #[test]
    fn a_failed_edit_changes_nothing() {
        let mut history = history();
        let before = history.project().clone();
        let result = history.edit(|p| {
            p.split_clip(50)?;
            p.set_clip_speed(1, 9999)
        });
        assert!(result.is_err());
        assert_eq!(*history.project(), before);
        assert!(!history.can_undo());
    }

    #[test]
    fn ids_of_undone_items_do_not_come_back() {
        let mut history = history();
        let first = history.edit(|p| p.split_clip(50)).unwrap();
        history.undo();
        let second = history
            .edit(|p| p.add_text(TextLayer::new("a", 0, 1)))
            .unwrap();
        assert!(second > first);
        assert_eq!(history.project().validate(), Ok(()));
    }

    #[test]
    fn one_drag_is_one_step() {
        let mut history = history();
        for speed in 101..150 {
            history
                .drag("speed", |p| p.set_clip_speed(1, speed))
                .unwrap();
        }
        assert!(history.drag("speed", |p| p.set_clip_speed(1, 0)).is_err());
        history.drag("speed", |p| p.set_clip_speed(1, 200)).unwrap();
        assert_eq!(steps(&history), 1);
        history
            .drag("volume", |p| p.set_clip_volume(1, 0.5))
            .unwrap();
        history.drag("speed", |p| p.set_clip_speed(1, 300)).unwrap();
        assert_eq!(steps(&history), 3);
        history.end_drag();
        history.drag("speed", |p| p.set_clip_speed(1, 400)).unwrap();
        assert_eq!(steps(&history), 4);
        history.edit(|p| p.set_clip_speed(1, 50)).unwrap();
        history.edit(|p| p.set_clip_speed(1, 60)).unwrap();
        assert_eq!(steps(&history), 6);

        // Undoing ends the drag as well.
        history.drag("speed", |p| p.set_clip_speed(1, 70)).unwrap();
        history.drag("speed", |p| p.set_clip_speed(1, 80)).unwrap();
        history.undo();
        assert_eq!(history.project().clips()[0].speed, 60);
        history.redo();
        history.drag("speed", |p| p.set_clip_speed(1, 90)).unwrap();
        history.undo();
        assert_eq!(history.project().clips()[0].speed, 80);
    }

    #[test]
    fn only_the_latest_steps_are_kept() {
        let mut history = history();
        for step in 1..=limits::UNDO_STEPS as u32 + 5 {
            history.edit(|p| p.trim_clip(1, 0, step % 100 + 1)).unwrap();
        }
        assert_eq!(steps(&history), limits::UNDO_STEPS);
        while history.undo() {}
        assert_eq!(history.project().clips()[0].end, 6);
    }
}
