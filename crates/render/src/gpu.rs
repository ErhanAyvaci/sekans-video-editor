use crate::RenderError;

/// A graphics device opened without a window, for export and tests.
///
/// The user interface does not need this: it passes its own device to
/// [`FrameRenderer::new`](crate::FrameRenderer::new).
#[derive(Debug, Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl Gpu {
    /// Opens the fastest available adapter.
    ///
    /// The `WGPU_BACKEND` environment variable (`vulkan`, `dx12`) overrides the backend choice.
    pub fn headless() -> Result<Self, RenderError> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY),
                ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
            });
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    ..Default::default()
                })
                .await?;
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("sekans headless device"),
                    ..Default::default()
                })
                .await?;
            Ok(Self { device, queue })
        })
    }

    /// Adapter name and backend, for logs.
    pub fn description(&self) -> String {
        let info = self.device.adapter_info();
        format!("{} ({})", info.name, info.backend)
    }
}
