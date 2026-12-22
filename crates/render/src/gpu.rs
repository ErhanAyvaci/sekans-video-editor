use std::{thread, time::Duration};

use crate::RenderError;

/// How often Vulkan is asked for before the computer counts as one without it. So far the second
/// attempt has always been enough.
const VULKAN_ATTEMPTS: u32 = 6;
const VULKAN_PAUSE: Duration = Duration::from_millis(30);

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
    /// Opens the fastest available adapter. The same computer always gets the same backend, because
    /// Vulkan and DirectX 12 round differently and their pictures are not equal byte for byte.
    ///
    /// The `WGPU_BACKEND` environment variable (`vulkan`, `dx12`) overrides the backend choice.
    pub fn headless() -> Result<Self, RenderError> {
        pollster::block_on(async {
            let adapter = instance()
                .await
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

/// The Vulkan loader sometimes reports `VK_INCOMPLETE` while another thread opens or closes a
/// device. That only means "ask again", but wgpu then goes on without Vulkan and without a word,
/// and the adapter would come from DirectX 12.
async fn instance() -> wgpu::Instance {
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    let mut attempt = 1;
    loop {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
        });
        let vulkan = wgpu::Backends::VULKAN;
        if !backends.contains(vulkan)
            || !instance.enumerate_adapters(vulkan).await.is_empty()
            || attempt == VULKAN_ATTEMPTS
        {
            return instance;
        }
        attempt += 1;
        thread::sleep(VULKAN_PAUSE);
    }
}
