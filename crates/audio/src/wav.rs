use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::{Frame, SAMPLE_RATE};

/// Writes a 16-bit stereo WAV file, replacing an existing one.
pub fn write_wav(path: &Path, sound: &[Frame]) -> io::Result<()> {
    let header = header(sound.len() as u64)?;
    let mut file = BufWriter::new(File::create(path)?);
    file.write_all(&header)?;
    write_samples(&mut file, sound)?;
    file.flush()
}

/// Everything before the samples. Fails if a WAV file cannot be that long (about 6 hours).
pub(crate) fn header(frames: u64) -> io::Result<Vec<u8>> {
    const HEADER_REST: u32 = 36;
    const FRAME_BYTES: u32 = 4;
    let data_len = u32::try_from(frames)
        .ok()
        .and_then(|frames| frames.checked_mul(FRAME_BYTES))
        .filter(|len| *len <= u32::MAX - HEADER_REST)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ses WAV için çok uzun"))?;

    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((HEADER_REST + data_len).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16u32.to_le_bytes());
    header.extend(1u16.to_le_bytes()); // PCM
    header.extend(2u16.to_le_bytes()); // channels
    header.extend(SAMPLE_RATE.to_le_bytes());
    header.extend((SAMPLE_RATE * FRAME_BYTES).to_le_bytes());
    header.extend((FRAME_BYTES as u16).to_le_bytes());
    header.extend(16u16.to_le_bytes()); // bits per sample
    header.extend(b"data");
    header.extend(data_len.to_le_bytes());
    Ok(header)
}

pub(crate) fn write_samples(file: &mut impl Write, sound: &[Frame]) -> io::Result<()> {
    for sample in sound.as_flattened() {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        file.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}
