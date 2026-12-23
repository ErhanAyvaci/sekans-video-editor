//! Makes small videos in which every picture shows its own number.
#![allow(dead_code, reason = "not every test uses all of it")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use sekans_audio::Frame;

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
/// The number is shown as 12 squares in 3 rows, lowest bit first.
const CELL: usize = 80;

/// Keeps one FFmpeg and one ffprobe waiting for input until this process ends. While one is
/// running, Windows starts another in 0.1 s instead of 0.8 s.
pub fn keep_ready() {
    static WAITING: OnceLock<Vec<Child>> = OnceLock::new();
    WAITING.get_or_init(|| {
        let start = |program: &str, args: &[&str]| {
            Command::new(program)
                .args(["-v", "quiet", "-f", "s16le", "-i", "pipe:0"])
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };
        vec![start("ffmpeg", &["-f", "null", "-"]), start("ffprobe", &[])]
    });
}

/// Runs FFmpeg with `input` on stdin.
pub fn ffmpeg(args: &[&str], input: &[u8]) {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    assert!(child.wait().unwrap().success(), "{args:?}");
}

/// Grey pictures numbered from 0. Number `white` is all white, if given.
pub fn pictures(count: usize, white: Option<usize>) -> Vec<u8> {
    let mut data = Vec::with_capacity(count * WIDTH * HEIGHT);
    for number in 0..count {
        for y in 0..HEIGHT {
            for column in 0..WIDTH / CELL {
                let bit = y / CELL * 4 + column;
                let on = number >> bit & 1 == 1 || white == Some(number);
                data.resize(data.len() + CELL, if on { 255 } else { 0 });
            }
        }
    }
    data
}

/// Reads the number back from a picture of any size.
pub fn number(rgba: &[u8], (width, height): (u32, u32)) -> usize {
    assert_eq!(rgba.len(), width as usize * height as usize * 4);
    (0..12)
        .filter(|bit| {
            let x = (bit % 4 * 2 + 1) * width as usize / 8;
            let y = (bit / 4 * 2 + 1) * height as usize / 6;
            rgba[(y * width as usize + x) * 4 + 1] > 128
        })
        .map(|bit| 1 << bit)
        .sum()
}

/// How the pictures are spread over time.
#[derive(Debug, Clone, Copy)]
pub enum Timing {
    Fps(u32, u32),
    /// 17 to 63 ms per picture.
    Variable,
}

impl Timing {
    /// Start of a picture in microseconds.
    pub fn start(self, number: usize) -> u64 {
        let n = number as u64;
        match self {
            Self::Fps(num, den) => (n * 1_000_000 * u64::from(den)).div_ceil(u64::from(num)),
            Self::Variable => (n * 40 + n * n * 7 % 24) * 1000,
        }
    }

    /// Number of the picture that is on the screen `frame / 60` s after the start.
    pub fn shown(self, frame: u64, count: usize) -> usize {
        // Pictures that come up to 1.5 ms late count as on time, more than any rounding needs.
        let now = frame * 1_000_000 / 60 + 1499;
        (0..count)
            .rfind(|number| self.start(*number) <= now)
            .unwrap()
    }
}

/// Encodes numbered pictures. `encode` holds the arguments for the output.
pub fn video(path: &Path, count: usize, timing: Timing, encode: &str) {
    let rate = match timing {
        Timing::Fps(num, den) => format!("{num}/{den}"),
        Timing::Variable => "25".into(),
    };
    let mut args = vec!["-f", "rawvideo", "-pix_fmt", "gray", "-s", "320x240"];
    args.extend(["-r", &rate, "-i", "pipe:0"]);
    if matches!(timing, Timing::Variable) {
        args.extend(["-vf", "settb=1/90000,setpts=(N*40+mod(N*N*7\\,24))*90"]);
        args.extend(["-fps_mode", "passthrough", "-enc_time_base", "1:90000"]);
    }
    args.extend(encode.split_whitespace());
    let path = path.to_str().unwrap();
    args.push(path);
    ffmpeg(&args, &pictures(count, None));
}

/// Writes 32-bit stereo samples for FFmpeg's `f32le` format.
pub fn write_sound(path: &Path, sound: &[Frame]) {
    let bytes: Vec<u8> = sound
        .as_flattened()
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    std::fs::write(path, bytes).unwrap();
}

/// Silence with a 1 kHz tone of 0.2 s from `start` on, in samples.
pub fn beep(length: usize, start: usize) -> Vec<Frame> {
    (0..length)
        .map(|n| match n.checked_sub(start) {
            Some(t @ 0..9600) => [(t as f32 * 1000.0 / 48_000.0 * std::f32::consts::TAU).sin(); 2]
                .map(|sample| sample * 0.5),
            _ => [0.0; 2],
        })
        .collect()
}

/// First sample that is clearly not silent.
pub fn onset(sound: &[Frame]) -> usize {
    sound.iter().position(|[left, _]| left.abs() > 0.1).unwrap()
}

/// A video with a white picture and a beep at the same moment, picture `at` of `count` at 60 FPS.
/// The delays move the pictures and the sound, in seconds.
pub fn flash_and_beep(
    path: &Path,
    count: usize,
    at: usize,
    [video, audio]: [f64; 2],
    encode: &str,
) {
    let sound = PathBuf::from(format!("{}.f32", path.display()));
    write_sound(&sound, &beep(count * 800, at * 800));
    let mut args = vec!["-f", "rawvideo", "-pix_fmt", "gray", "-s", "320x240"];
    args.extend(["-r", "60", "-i", "pipe:0"]);
    args.extend(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i"]);
    args.push(sound.to_str().unwrap());
    let video = format!("setpts=PTS+{video}/TB");
    let audio = format!("asetpts=PTS+{audio}/TB");
    args.extend(["-vf", &video, "-af", &audio]);
    args.extend(encode.split_whitespace());
    args.push(path.to_str().unwrap());
    ffmpeg(&args, &pictures(count, Some(at)));
    std::fs::remove_file(sound).unwrap();
}
