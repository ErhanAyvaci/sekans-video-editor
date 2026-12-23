use thiserror::Error;

/// Why a frame could not be rendered or read back.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no usable graphics adapter: {0}")]
    NoAdapter(#[from] wgpu::RequestAdapterError),
    #[error("the graphics device could not be opened: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the {0} backend is not supported")]
    UnsupportedBackend(wgpu::Backend),
    #[error("waiting for the graphics device failed: {0}")]
    Poll(#[from] wgpu::PollError),
    #[error("the frame could not be read from the graphics device: {0}")]
    Readback(String),
    #[error("{width}x{height} boyutunda görüntü çizilemez (en fazla {limit}x{limit})")]
    PictureSize { width: u32, height: u32, limit: u32 },
    #[error("görüntü verisi eksik veya fazla: {expected} bayt yerine {actual} bayt")]
    PictureData { expected: u64, actual: u64 },
}
