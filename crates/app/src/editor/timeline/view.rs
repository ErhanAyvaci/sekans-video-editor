//! Which part of the project the timeline shows, and how large.

/// Points per frame when single frames are easy to tell apart.
const LARGEST: f32 = 20.0;
/// The timeline can always show this many frames at once, or a bit more than the whole project.
const SMALLEST_SPAN: f64 = 7200.0;
/// What an empty timeline shows: half a minute.
const EMPTY_SPAN: f64 = 1800.0;
/// Share of the width that stays free behind the end.
const FREE: f64 = 0.05;

pub struct View {
    /// Frame at the left edge, with fraction.
    first: f64,
    /// Points per frame.
    scale: f32,
    /// Points.
    width: f32,
    /// Last frame of the project, with everything that lies behind the video.
    end: u64,
    /// Shows everything as soon as the width is known.
    fits: bool,
}

impl View {
    pub fn new() -> Self {
        Self {
            first: 0.0,
            scale: 0.5,
            width: 0.0,
            end: 0,
            fits: true,
        }
    }

    /// Call it before drawing. While something is dragged, nothing jumps back into view.
    pub fn update(&mut self, width: f32, end: u64, is_dragging: bool) {
        self.width = width.max(1.0);
        self.end = end;
        if std::mem::take(&mut self.fits) {
            self.scale = self.width / self.whole() as f32;
            self.first = 0.0;
        }
        self.scale = self.scale.clamp(self.smallest(), LARGEST);
        self.first = self.first.max(0.0);
        if !is_dragging {
            self.first = self.first.min(self.last_first());
        }
    }

    pub fn fit(&mut self) {
        self.fits = true;
    }

    /// Frames of the project with some space behind it.
    fn whole(&self) -> f64 {
        if self.end == 0 {
            EMPTY_SPAN
        } else {
            self.end as f64 / (1.0 - FREE)
        }
    }

    fn smallest(&self) -> f32 {
        (f64::from(self.width) / self.whole().max(SMALLEST_SPAN)) as f32
    }

    /// Frames that fit into the width.
    pub fn span(&self) -> f64 {
        f64::from(self.width / self.scale)
    }

    fn last_first(&self) -> f64 {
        (self.end as f64 - (1.0 - FREE) * self.span()).max(0.0)
    }

    pub fn first(&self) -> f64 {
        self.first
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Distance from the left edge.
    pub fn x(&self, frame: f64) -> f32 {
        ((frame - self.first) * f64::from(self.scale)) as f32
    }

    /// Frame at this distance from the left edge, may be negative.
    pub fn frame(&self, x: f32) -> f64 {
        self.first + f64::from(x / self.scale)
    }

    /// Makes everything larger by `factor`. What is at `x` stays there.
    pub fn zoom(&mut self, factor: f32, x: f32) {
        let frame = self.frame(x);
        self.scale = (self.scale * factor).clamp(self.smallest(), LARGEST);
        self.first = frame - f64::from(x / self.scale);
    }

    /// Shows what is `points` further to the right.
    pub fn scroll(&mut self, points: f32) {
        self.first = (self.first + f64::from(points / self.scale)).max(0.0);
    }

    /// Shows this frame, near the left edge if it was not visible.
    pub fn reveal(&mut self, frame: u64) {
        let x = self.x(frame as f64);
        if !(0.0..=self.width).contains(&x) {
            self.first = (frame as f64 - 0.05 * self.span()).max(0.0);
        }
    }

    /// Start and end of what is visible, as shares of everything. `None` if that is everything.
    pub fn visible_share(&self) -> Option<(f32, f32)> {
        let all = self.span() + self.last_first().max(self.first);
        let share = |frame: f64| (frame / all) as f32;
        (self.span() < 0.999 * all).then(|| (share(self.first), share(self.first + self.span())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(end: u64) -> View {
        let mut view = View::new();
        view.update(900.0, end, false);
        view
    }

    #[test]
    fn at_first_everything_is_visible() {
        for end in [0, 1, 60, 36_000, 1_000_000] {
            let view = view(end);
            assert_eq!(view.visible_share(), None, "{end}");
            if end >= 60 {
                assert!((800.0..900.0).contains(&view.x(end as f64)), "{end}");
            }
        }
    }

    #[test]
    fn zooming_keeps_the_place_under_the_mouse() {
        let mut view = view(36_000);
        for _ in 0..3 {
            let before = view.frame(400.0);
            view.zoom(1.5, 400.0);
            view.update(900.0, 36_000, false);
            assert!((view.frame(400.0) - before).abs() < 0.1);
        }
        let (start, end) = view.visible_share().unwrap();
        assert!(start > 0.0 && end < 1.0);
        view.zoom(1e9, 0.0);
        assert_eq!(view.scale(), LARGEST);
        view.fit();
        view.update(900.0, 36_000, false);
        assert_eq!(view.visible_share(), None);
    }

    #[test]
    fn scrolling_stops_at_both_ends() {
        let mut view = view(36_000);
        view.zoom(10.0, 0.0);
        view.scroll(-1000.0);
        view.update(900.0, 36_000, false);
        assert_eq!(view.first(), 0.0);
        view.scroll(1e6);
        view.update(900.0, 36_000, false);
        assert!(view.x(36_000.0) > 800.0);
        view.reveal(10);
        assert!((0.0..900.0).contains(&view.x(10.0)));
    }
}
