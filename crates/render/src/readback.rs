use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

use crate::{FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, RenderError};

const ROW_BYTES: u32 = FRAME_WIDTH * 4;
/// Texture copies need rows aligned to 256 bytes, so 4320 becomes 4352.
const PADDED_ROW_BYTES: u32 = ROW_BYTES.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
/// Keeps a hung driver from freezing the export forever.
const TIMEOUT: Duration = Duration::from_secs(10);

/// CPU-readable buffer that receives a copy of the frame texture.
pub(crate) struct Readback {
    buffer: wgpu::Buffer,
}

impl Readback {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self {
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("frame readback"),
                size: u64::from(PADDED_ROW_BYTES) * u64::from(FRAME_HEIGHT),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
        }
    }

    /// Copies the texture and waits for the pixels, for at most [`TIMEOUT`] in total.
    pub(crate) fn read(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Result<Vec<u8>, RenderError> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame readback"),
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(PADDED_ROW_BYTES),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        let deadline = Instant::now() + TIMEOUT;
        let submission = queue.submit([encoder.finish()]);

        let (sender, receiver) = mpsc::channel();
        self.buffer
            .map_async(wgpu::MapMode::Read, .., move |result| {
                // The receiver is only gone if waiting already failed.
                let _ = sender.send(result);
            });
        let pixels = device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(TIMEOUT),
            })
            .map_err(RenderError::from)
            .and_then(|_| {
                // If another thread polls the same device (egui does), that thread may run the
                // callback, and it can still be on its way when our own poll returns.
                receiver
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|error| match error {
                        RecvTimeoutError::Timeout => wgpu::PollError::Timeout.into(),
                        RecvTimeoutError::Disconnected => RenderError::Readback(error.to_string()),
                    })?
                    .map_err(|error| RenderError::Readback(error.to_string()))?;
                let mapped = self
                    .buffer
                    .get_mapped_range(..)
                    .map_err(|error| RenderError::Readback(error.to_string()))?;
                Ok(strip_row_padding(
                    &mapped,
                    ROW_BYTES as usize,
                    PADDED_ROW_BYTES as usize,
                ))
            });
        // Also cancels a mapping that is still pending after an error.
        self.buffer.unmap();
        pixels
    }
}

/// Drops the alignment bytes at the end of each row.
fn strip_row_padding(padded: &[u8], row_bytes: usize, padded_row_bytes: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(FRAME_BYTES);
    for row in padded.chunks_exact(padded_row_bytes) {
        pixels.extend_from_slice(&row[..row_bytes]);
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rows_are_aligned_for_the_copy() {
        assert_eq!((ROW_BYTES, PADDED_ROW_BYTES), (4320, 4352));
    }

    #[test]
    fn padding_is_removed_from_every_row() {
        let padded = [1, 2, 3, 0, 0, 4, 5, 6, 0, 0, 7, 8, 9, 0, 0];
        assert_eq!(
            strip_row_padding(&padded, 3, 5),
            [1, 2, 3, 4, 5, 6, 7, 8, 9]
        );
    }

    #[test]
    fn full_frame_keeps_every_row_in_place() {
        let mut padded = Vec::new();
        for row in 0..FRAME_HEIGHT {
            padded.extend(std::iter::repeat_n((row % 251) as u8, ROW_BYTES as usize));
            padded.resize(padded.len() + (PADDED_ROW_BYTES - ROW_BYTES) as usize, 255);
        }

        let pixels = strip_row_padding(&padded, ROW_BYTES as usize, PADDED_ROW_BYTES as usize);

        assert_eq!(pixels.len(), FRAME_BYTES);
        for (row, bytes) in pixels.chunks(ROW_BYTES as usize).enumerate() {
            assert!(
                bytes.iter().all(|&byte| byte == (row % 251) as u8),
                "row {row}"
            );
        }
    }
}
