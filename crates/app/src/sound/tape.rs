//! A finished sound that would take up too much memory: a minute has 11 MB even in 16 bits.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write as _},
    path::Path,
    process,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
};

use sekans_audio::Frame;

/// Bytes of one stereo sample.
const FRAME_BYTES: usize = 4;
/// Samples that are read at once.
const BLOCK: usize = 256;

/// Holds the sound in a file that disappears together with it.
#[derive(Debug)]
pub struct Tape {
    file: Mutex<File>,
    length: u64,
}

/// Two tapes are only equal if they are the same one.
impl PartialEq for Tape {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Tape {
    /// Fills `out` from sample `from` on. What cannot be read stays as it is.
    pub fn read(&self, from: u64, out: &mut [Frame]) {
        let _ = self.try_read(from, out);
    }

    fn try_read(&self, from: u64, out: &mut [Frame]) -> io::Result<()> {
        let left = self.length.saturating_sub(from);
        let count = usize::try_from(left).map_or(out.len(), |left| left.min(out.len()));
        if count == 0 {
            return Ok(());
        }
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(from * FRAME_BYTES as u64))?;
        let mut bytes = [0; BLOCK * FRAME_BYTES];
        for block in out[..count].chunks_mut(BLOCK) {
            let bytes = &mut bytes[..block.len() * FRAME_BYTES];
            file.read_exact(bytes)?;
            for (sample, bytes) in block
                .as_flattened_mut()
                .iter_mut()
                .zip(bytes.as_chunks::<2>().0)
            {
                *sample = f32::from(i16::from_le_bytes(*bytes)) / f32::from(i16::MAX);
            }
        }
        Ok(())
    }
}

/// A [`Tape`] that is not complete yet.
pub struct Recorder {
    file: BufWriter<File>,
    length: u64,
}

impl Recorder {
    /// The folder is created if needed.
    pub fn start(folder: &Path) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(folder)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("ses-{}-{number}.tmp", process::id()));
        Ok(Self {
            file: BufWriter::new(vanishing(&path)?),
            length: 0,
        })
    }

    pub fn write(&mut self, sound: &[Frame]) -> io::Result<()> {
        for sample in sound.as_flattened() {
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            self.file.write_all(&value.to_le_bytes())?;
        }
        self.length += sound.len() as u64;
        Ok(())
    }

    pub fn finish(self) -> io::Result<Tape> {
        let file = self.file.into_inner().map_err(|error| error.into_error())?;
        Ok(Tape {
            file: Mutex::new(file),
            length: self.length,
        })
    }
}

/// Creates a file that Windows deletes when it is closed, even after a crash. As long as there is
/// enough memory it is hardly ever written to the disk.
fn vanishing(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const READ_WRITE_DELETE: u32 = 0x8000_0000 | 0x4000_0000 | 0x0001_0000;
        const TEMPORARY: u32 = 0x0000_0100;
        const DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options
            .access_mode(READ_WRITE_DELETE)
            .custom_flags(TEMPORARY | DELETE_ON_CLOSE);
    }
    options.open(path)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::settings::store::tests::TestFolder;

    /// A tape whose sample `n` is `value(n)` on both sides.
    pub fn tape(folder: &TestFolder, length: usize, value: impl Fn(usize) -> f32) -> Tape {
        let mut recorder = Recorder::start(&folder.0).unwrap();
        let sound: Vec<_> = (0..length).map(|n| [value(n); 2]).collect();
        recorder.write(&sound).unwrap();
        recorder.finish().unwrap()
    }

    #[test]
    fn it_gives_back_every_part_and_leaves_no_file() {
        let folder = TestFolder::new();
        let tape = tape(&folder, 1000, |n| n as f32 / 1000.0);
        let mut out = [[9.0; 2]; 600];
        tape.read(700, &mut out);
        for (n, frame) in out.iter().enumerate() {
            let wanted = if n < 300 {
                (700 + n) as f32 / 1000.0
            } else {
                9.0
            };
            assert!((frame[0] - wanted).abs() < 1e-4, "{n}");
        }
        tape.read(u64::MAX, &mut out);
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
        drop(tape);
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }
}
