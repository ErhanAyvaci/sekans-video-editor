use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::{Frame, SAMPLE_RATE};

/// Writes a 16-bit stereo WAV file, replacing an existing one.
pub fn write_wav(path: &Path, sound: &[Frame]) -> io::Result<()> {
    const HEADER_REST: u32 = 36;
    const FRAME_BYTES: u32 = 4;
    let data_len = u32::try_from(sound.len())
        .ok()
        .and_then(|frames| frames.checked_mul(FRAME_BYTES))
        .filter(|len| *len <= u32::MAX - HEADER_REST)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ses WAV için çok uzun"))?;

    let mut file = BufWriter::new(File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(HEADER_REST + data_len).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?; // PCM
    file.write_all(&2u16.to_le_bytes())?; // channels
    file.write_all(&SAMPLE_RATE.to_le_bytes())?;
    file.write_all(&(SAMPLE_RATE * FRAME_BYTES).to_le_bytes())?;
    file.write_all(&(FRAME_BYTES as u16).to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?; // bits per sample
    file.write_all(b"data")?;
    file.write_all(&data_len.to_le_bytes())?;
    for sample in sound.as_flattened() {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        file.write_all(&value.to_le_bytes())?;
    }
    file.flush()
}
