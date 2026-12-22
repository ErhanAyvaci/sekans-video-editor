//! Draws two videos side by side and tells exactly where their frames differ.

use std::fmt;
use std::panic::resume_unwind;
use std::sync::mpsc;
use std::thread;

use sekans_config::ProjectConfig;
use sekans_export::{CancelToken, ExportError, draw_frames};

const WIDTH: usize = 1080;

/// Parts of the frame from top to bottom, as rows. Texts are drawn over the arena.
const REGIONS: [(&str, std::ops::Range<usize>); 7] = [
    ("üst boşluk", 0..202),
    ("başlık", 202..306),
    ("alt başlık", 306..378),
    ("oyun alanı", 378..1234),
    ("sayaç", 1234..1362),
    ("ilerleme çubuğu", 1362..1418),
    ("alt boşluk", 1418..1920),
];

/// How two drawings of the same frame differ.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub frame: usize,
    /// Pixels in which at least one channel differs.
    pub pixels: usize,
    /// Largest difference of one channel.
    pub largest: u8,
    /// Left, top, right and bottom of the box around them; right and bottom are included.
    pub bounds: [usize; 4],
    /// Differing pixels per region, only regions that have some.
    pub regions: Vec<(&'static str, usize)>,
    /// Place of the first one and its value in both drawings.
    pub first: ([usize; 2], [u8; 4], [u8; 4]),
}

impl Difference {
    /// `None` if the frames are equal byte for byte.
    pub fn of(frame: usize, a: &[u8], b: &[u8]) -> Option<Self> {
        assert_eq!(a.len(), b.len());
        if a == b {
            return None;
        }
        let (mut pixels, mut largest) = (0, 0);
        let mut bounds = [usize::MAX, usize::MAX, 0, 0];
        let mut regions = REGIONS.map(|(name, _)| (name, 0));
        let mut first = None;
        let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
        for (index, (a, b)) in pairs.enumerate().filter(|(_, (a, b))| a != b) {
            let (x, y) = (index % WIDTH, index / WIDTH);
            pixels += 1;
            for (a, b) in a.iter().zip(b) {
                largest = largest.max(a.abs_diff(*b));
            }
            let [left, top, right, bottom] = bounds;
            bounds = [left.min(x), top.min(y), right.max(x), bottom.max(y)];
            let region = REGIONS.iter().position(|(_, rows)| rows.contains(&y));
            regions[region.unwrap()].1 += 1;
            first.get_or_insert(([x, y], *a, *b));
        }
        Some(Self {
            frame,
            pixels,
            largest,
            bounds,
            regions: regions
                .into_iter()
                .filter(|(_, count)| *count > 0)
                .collect(),
            first: first.unwrap(),
        })
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [left, top, right, bottom] = self.bounds;
        let ([x, y], a, b) = self.first;
        write!(
            f,
            "kare {} farklı: {} piksel, en büyük fark {}, yer x {left}..={right} y {top}..={bottom} (",
            self.frame, self.pixels, self.largest
        )?;
        for (index, (name, count)) in self.regions.iter().enumerate() {
            let comma = if index == 0 { "" } else { ", " };
            write!(f, "{comma}{name}: {count}")?;
        }
        write!(f, "); ilk piksel ({x}, {y}): {a:?} ve {b:?}")
    }
}

/// Draws both videos at the same time, each on its own graphics device, and passes every pair of
/// frames to `pair` with its number. Panics with the reason if one of the drawings fails or ends
/// early, so that this is never mistaken for a different picture. Returns the number of frames.
pub fn draw_both(
    config: &ProjectConfig,
    other: &ProjectConfig,
    mut pair: impl FnMut(usize, &[u8], &[u8]),
) -> usize {
    let cancel = &CancelToken::new();
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(1);
        let drawing = scope.spawn(move || {
            draw_frames(other, cancel, |rgba| {
                // Fails when the first drawing has stopped.
                sender
                    .send(rgba.to_vec())
                    .map_err(|_| ExportError::Cancelled)
            })
        });
        let mut compared = 0;
        let mut other_ended = false;
        let own = draw_frames(config, cancel, |rgba| {
            let Ok(frame) = receiver.recv() else {
                other_ended = true;
                return Err(ExportError::Cancelled);
            };
            pair(compared, rgba, &frame);
            compared += 1;
            Ok(())
        });
        let too_long = own.is_ok() && receiver.recv().is_ok();
        drop(receiver);
        let other = drawing.join().unwrap_or_else(|panic| resume_unwind(panic));

        if other_ended {
            match other {
                Ok(frames) => panic!("öbür çizim erken bitti: {frames} kare"),
                Err(error) => panic!(
                    "öbür çizim {compared} kareden sonra hata verdi: {error} ({:?})",
                    error.detail()
                ),
            }
        }
        if let Err(error) = own {
            panic!(
                "ilk çizim {compared} kareden sonra hata verdi: {error} ({:?})",
                error.detail()
            );
        }
        assert!(!too_long, "öbür çizim {compared} kareden uzun");
        assert_eq!(other.unwrap(), compared as u64);
        compared
    })
}
