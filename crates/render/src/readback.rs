use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

use crate::{FRAME_BYTES, FRAME_HEIGHT, FRAME_WIDTH, RenderError};

const ROW_BYTES: u32 = FRAME_WIDTH * 4;
/// Texture copies need rows aligned to 256 bytes, so 4320 becomes 4352.
const PADDED_ROW_BYTES: u32 = ROW_BYTES.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
/// Keeps a hung driver from freezing the export forever.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Frames that may be on their way at once in a [`FrameReader`].
const FRAMES_IN_FLIGHT: usize = 3;

/// Something that keeps its last frame in a texture of the size of the frame: a
/// [`FrameRenderer`](crate::FrameRenderer) or a [`Compositor`](crate::Compositor).
pub trait FrameSource {
    /// Where the frame lies and what reading it needs.
    fn source(&self) -> (&wgpu::Device, &wgpu::Queue, &wgpu::Texture);
}

/// Reads a series of frames without waiting for each one.
///
/// The graphics device works on the next frames while finished ones are copied, so frames come out
/// a few calls after they went in, always in the same order and with the same bytes as
/// [`FrameRenderer::read_rgba`](crate::FrameRenderer::read_rgba).
///
/// ```text
/// let mut reader = FrameReader::new(&renderer);
/// for every frame {
///     renderer.render(..);
///     if let Some(pixels) = reader.push(&renderer)? { write(pixels); }
/// }
/// while let Some(pixels) = reader.pop()? { write(pixels); }
/// ```
///
/// After an error frames are missing; start again with a new reader.
pub struct FrameReader {
    device: wgpu::Device,
    free: Vec<ReadBuffer>,
    /// Oldest first.
    waiting: VecDeque<(ReadBuffer, PendingRead)>,
    /// The frame handed out last.
    pixels: Vec<u8>,
}

impl FrameReader {
    /// For frames of this renderer, or of another one on the same graphics device.
    pub fn new(renderer: &impl FrameSource) -> Self {
        let (device, ..) = renderer.source();
        Self {
            free: (0..FRAMES_IN_FLIGHT)
                .map(|_| ReadBuffer::new(device))
                .collect(),
            waiting: VecDeque::with_capacity(FRAMES_IN_FLIGHT),
            pixels: Vec::with_capacity(FRAME_BYTES),
            device: device.clone(),
        }
    }

    /// Queues the frame rendered last. Once enough frames are on their way, returns the oldest one
    /// in the format of [`FrameRenderer::read_rgba`](crate::FrameRenderer::read_rgba).
    pub fn push(&mut self, renderer: &impl FrameSource) -> Result<Option<&[u8]>, RenderError> {
        let full = self.free.is_empty();
        if full {
            self.take_oldest()?;
        }
        let Some(buffer) = self.free.pop() else {
            // Never drop a frame silently.
            let reason = "the reader has failed before".to_owned();
            return Err(RenderError::Readback(reason));
        };
        let (device, queue, texture) = renderer.source();
        let pending = buffer.start(device, queue, texture);
        self.waiting.push_back((buffer, pending));
        Ok(full.then_some(self.pixels.as_slice()))
    }

    /// Returns the next frame that is still on its way, or `None` after the last one. Call it
    /// until then when all frames are rendered.
    pub fn pop(&mut self) -> Result<Option<&[u8]>, RenderError> {
        let taken = self.take_oldest()?;
        Ok(taken.then_some(self.pixels.as_slice()))
    }

    /// Moves the oldest waiting frame to `pixels`; `false` if there is none.
    fn take_oldest(&mut self) -> Result<bool, RenderError> {
        let Some((buffer, pending)) = self.waiting.pop_front() else {
            return Ok(false);
        };
        // After an error the buffer is given up: on a lost device even unmapping it would panic.
        buffer.finish(&self.device, pending, &mut self.pixels)?;
        buffer.0.unmap();
        self.free.push(buffer);
        Ok(true)
    }
}

/// CPU-readable buffer that receives a copy of the frame texture.
pub(crate) struct ReadBuffer(wgpu::Buffer);

/// A copy that the graphics device may still be working on.
struct PendingRead {
    submission: wgpu::SubmissionIndex,
    mapped: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

impl ReadBuffer {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame readback"),
            size: u64::from(PADDED_ROW_BYTES) * u64::from(FRAME_HEIGHT),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }))
    }

    /// Copies the texture and waits for the pixels.
    pub(crate) fn read(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Result<Vec<u8>, RenderError> {
        let mut pixels = Vec::with_capacity(FRAME_BYTES);
        let pending = self.start(device, queue, texture);
        let result = self.finish(device, pending, &mut pixels);
        // Also cancels a mapping that is still pending after an error.
        self.0.unmap();
        result.map(|()| pixels)
    }

    fn start(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> PendingRead {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame readback"),
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.0,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(PADDED_ROW_BYTES),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        let submission = queue.submit([encoder.finish()]);
        let (sender, mapped) = mpsc::channel();
        self.0.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver is only gone if waiting already failed.
            let _ = sender.send(result);
        });
        PendingRead { submission, mapped }
    }

    /// Waits for a copy, for at most [`TIMEOUT`] in total, and replaces `pixels` with it. The
    /// buffer stays mapped.
    fn finish(
        &self,
        device: &wgpu::Device,
        pending: PendingRead,
        pixels: &mut Vec<u8>,
    ) -> Result<(), RenderError> {
        let deadline = Instant::now() + TIMEOUT;
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(pending.submission),
                timeout: Some(TIMEOUT),
            })
            .map_err(RenderError::from)
            .and_then(|_| {
                // If another thread polls the same device (egui does), that thread may run the
                // callback, and it can still be on its way when our own poll returns.
                pending
                    .mapped
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .map_err(|error| match error {
                        RecvTimeoutError::Timeout => wgpu::PollError::Timeout.into(),
                        RecvTimeoutError::Disconnected => RenderError::Readback(error.to_string()),
                    })?
                    .map_err(|error| RenderError::Readback(error.to_string()))?;
                let mapped = self
                    .0
                    .get_mapped_range(..)
                    .map_err(|error| RenderError::Readback(error.to_string()))?;
                strip_row_padding(
                    &mapped,
                    ROW_BYTES as usize,
                    PADDED_ROW_BYTES as usize,
                    pixels,
                );
                Ok(())
            })
    }
}

/// Replaces `pixels` with the rows without the alignment bytes at their ends.
fn strip_row_padding(
    padded: &[u8],
    row_bytes: usize,
    padded_row_bytes: usize,
    pixels: &mut Vec<u8>,
) {
    pixels.clear();
    for row in padded.chunks_exact(padded_row_bytes) {
        pixels.extend_from_slice(&row[..row_bytes]);
    }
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
        let mut pixels = vec![42; 20];
        strip_row_padding(&padded, 3, 5, &mut pixels);
        assert_eq!(pixels, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn full_frame_keeps_every_row_in_place() {
        let mut padded = Vec::new();
        for row in 0..FRAME_HEIGHT {
            padded.extend(std::iter::repeat_n((row % 251) as u8, ROW_BYTES as usize));
            padded.resize(padded.len() + (PADDED_ROW_BYTES - ROW_BYTES) as usize, 255);
        }

        let mut pixels = Vec::new();
        strip_row_padding(
            &padded,
            ROW_BYTES as usize,
            PADDED_ROW_BYTES as usize,
            &mut pixels,
        );

        assert_eq!(pixels.len(), FRAME_BYTES);
        for (row, bytes) in pixels.chunks(ROW_BYTES as usize).enumerate() {
            assert!(
                bytes.iter().all(|&byte| byte == (row % 251) as u8),
                "row {row}"
            );
        }
    }
}
