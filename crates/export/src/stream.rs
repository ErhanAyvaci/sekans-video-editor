use std::sync::mpsc;
use std::thread;

use crate::{ExportError, Mp4Writer};

/// Frames that may wait between drawing and FFmpeg. Evens out short delays on either side; each
/// one takes 8 MB.
const QUEUE: usize = 4;

/// Takes one RGBA frame.
pub(crate) type Sink<'a> = &'a mut dyn FnMut(&[u8]) -> Result<(), ExportError>;

/// Runs `draw` and sends its frames to `writer` on a second thread, so that neither has to wait
/// for the other. Calls `written` with the number of frames that FFmpeg has taken.
///
/// Returns the writer, ready to finish. If anything fails, the writer and its files are gone by
/// the time this returns or unwinds.
pub(crate) fn stream<T>(
    mut writer: Mp4Writer,
    mut written: impl FnMut(u64) + Send,
    draw: impl FnOnce(Sink) -> Result<T, ExportError>,
) -> Result<(Mp4Writer, T), ExportError> {
    thread::scope(|scope| {
        let (sender, frames) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (give_back, used) = mpsc::channel::<Vec<u8>>();
        let writing = scope.spawn(move || {
            for (index, frame) in (1..).zip(frames) {
                writer.write_frame(&frame)?;
                written(index);
                // Nobody needs the memory any more once everything is drawn.
                let _ = give_back.send(frame);
            }
            Ok::<_, ExportError>(writer)
        });

        let drawn = draw(&mut |pixels| {
            let mut frame = used.try_recv().unwrap_or_default();
            frame.clear();
            frame.extend_from_slice(pixels);
            // Only fails after the writer has stopped, and then its own error is reported.
            sender.send(frame).map_err(|_| ExportError::ffmpeg(""))
        });
        // Tells the writer that this was the last frame.
        drop(sender);
        let writer = writing
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        Ok((writer, drawn?))
    })
}
