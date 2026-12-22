//! Synthetic picture and sound shared by the tests and the `encode_trial` example.
#![allow(dead_code, reason = "not every test uses all of it")]

use std::fs;
use std::path::Path;
use std::process::Command;

use sekans_export::{OutputDate, VideoSpec};

pub const SPEC: VideoSpec = VideoSpec::SHORTS;
pub const FRAMES: u64 = 120;
pub const DATE: OutputDate = OutputDate {
    year: 2026,
    month: 12,
    day: 22,
};

const W: usize = 1080;
const H: usize = 1920;
const BACKGROUND: [u8; 3] = [24, 24, 32];
const WHITE: [u8; 3] = [255, 255, 255];

/// A flat block of known colour, as `x, y, width, height`.
pub struct Block {
    pub name: &'static str,
    pub rect: [usize; 4],
    pub rgb: [u8; 3],
}

pub const BLOCKS: [Block; 8] = [
    block("kırmızı", 0, 0, [255, 0, 0]),
    block("yeşil", 270, 0, [0, 255, 0]),
    block("mavi", 540, 0, [0, 0, 255]),
    block("beyaz", 810, 0, WHITE),
    block("gri", 0, 300, [128, 128, 128]),
    block("turuncu", 270, 300, [255, 128, 0]),
    block("turkuaz", 540, 300, [0, 180, 170]),
    block("mor", 810, 300, [120, 40, 200]),
];

const fn block(name: &'static str, x: usize, y: usize, rgb: [u8; 3]) -> Block {
    Block {
        name,
        rect: [x, y, 270, 300],
        rgb,
    }
}

/// Position of the white square that moves 8 pixels to the right per frame.
fn mover(frame: u64) -> [usize; 4] {
    [frame as usize * 8, 1000, 120, 120]
}

/// Cells that show the frame number in binary, lowest bit on the left.
fn bit_cell(bit: usize) -> [usize; 4] {
    [60 + bit * 140, 1600, 120, 120]
}

/// Draws one RGBA frame.
pub fn draw(frame: u64, rgba: &mut Vec<u8>) {
    rgba.clear();
    rgba.resize(SPEC.frame_len(), 255);
    fill(rgba, [0, 0, W, H], BACKGROUND);
    for block in &BLOCKS {
        fill(rgba, block.rect, block.rgb);
    }
    // A wrong row length would bend this diagonal and the vertical block edges.
    for y in 640..960 {
        fill(rgba, [(y - 640) * 3, y, 12, 1], [255, 220, 0]);
    }
    fill(rgba, mover(frame), WHITE);
    for bit in 0..7 {
        let on = frame >> bit & 1 == 1;
        fill(rgba, bit_cell(bit), if on { WHITE } else { [0, 0, 0] });
    }
}

fn fill(rgba: &mut [u8], [x, y, w, h]: [usize; 4], [r, g, b]: [u8; 3]) {
    for row in rgba
        .as_chunks_mut::<{ W * 4 }>()
        .0
        .iter_mut()
        .skip(y)
        .take(h)
    {
        row[x * 4..(x + w) * 4]
            .as_chunks_mut::<4>()
            .0
            .fill([r, g, b, 255]);
    }
}

/// What was measured in a decoded frame.
#[derive(Debug)]
pub struct Measured {
    /// Frame number read from the binary cells.
    pub index: u64,
    /// Per block: name, mean colour and largest per-channel error.
    pub blocks: Vec<(&'static str, [f64; 3], u8)>,
    /// First bright column of the moving square.
    pub mover_x: usize,
}

impl Measured {
    /// Largest per-channel error over all blocks.
    pub fn max_error(&self) -> u8 {
        self.blocks.iter().map(|block| block.2).max().unwrap_or(0)
    }
}

/// Reads the known content back from a decoded RGBA frame.
pub fn measure(rgba: &[u8]) -> Measured {
    let pixel = |x: usize, y: usize| -> [u8; 3] {
        let at = (y * W + x) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    };
    let blocks: Vec<_> = BLOCKS
        .iter()
        .map(|block| {
            // Chroma is stored at half resolution, so colours blend right at the edges.
            const MARGIN: usize = 8;
            let [x, y, w, h] = block.rect;
            let (mut sum, mut worst, mut count) = ([0u64; 3], 0, 0u64);
            for py in y + MARGIN..y + h - MARGIN {
                for px in x + MARGIN..x + w - MARGIN {
                    let actual = pixel(px, py);
                    for channel in 0..3 {
                        sum[channel] += u64::from(actual[channel]);
                        worst = worst.max(actual[channel].abs_diff(block.rgb[channel]));
                    }
                    count += 1;
                }
            }
            let mean = sum.map(|total| total as f64 / count as f64);
            (block.name, mean, worst)
        })
        .collect();
    let index = (0..7)
        .filter(|&bit| {
            let [x, y, w, h] = bit_cell(bit);
            pixel(x + w / 2, y + h / 2)[1] > 128
        })
        .map(|bit| 1 << bit)
        .sum();
    let [_, y, _, h] = mover(0);
    let mover_x = (0..W).find(|&x| pixel(x, y + h / 2)[1] > 140).unwrap_or(W);
    Measured {
        index,
        blocks,
        mover_x,
    }
}

/// Expected left edge of the moving square.
pub fn expected_mover_x(frame: u64) -> usize {
    mover(frame)[0]
}

/// Decodes a video and passes every RGBA frame to `check`.
pub fn decode(path: &Path, mut check: impl FnMut(u64, &[u8])) -> u64 {
    use std::io::Read;
    use std::process::Stdio;

    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-fps_mode", "passthrough"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg başlamadı");
    let mut stdout = child.stdout.take().expect("stdout yok");
    let mut frame = vec![0; SPEC.frame_len()];
    let mut count = 0;
    while stdout.read_exact(&mut frame).is_ok() {
        check(count, &frame);
        count += 1;
    }
    assert!(child.wait().expect("ffmpeg beklenemedi").success());
    count
}

/// Writes a 48 kHz stereo 16-bit WAV: 440 Hz on the left, 660 Hz on the right.
pub fn write_wav(path: &Path, seconds: f64) {
    const RATE: u32 = 48_000;
    let samples = (seconds * f64::from(RATE)) as u32;
    let data_len = samples * 4;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in 0..samples {
        let time = f64::from(sample) / f64::from(RATE);
        for hz in [440.0, 660.0] {
            let value = (time * hz * std::f64::consts::TAU).sin() * 0.25;
            wav.extend_from_slice(&((value * f64::from(i16::MAX)) as i16).to_le_bytes());
        }
    }
    fs::write(path, wav).expect("WAV yazılamadı");
}
