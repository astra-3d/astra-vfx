use std::fmt;
use std::sync::Arc;

use wgpu::BufferUsages as Usage;

use crate::meter::Meter;

/// Why there is no graphics card to work with, or no answer from it.
#[derive(Debug)]
pub enum GpuError {
    /// Not even a software driver was found.
    NoAdapter(wgpu::RequestAdapterError),
    /// The driver refused.
    NoDevice(wgpu::RequestDeviceError),
    /// Results could not be read back.
    Read(String),
}
impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(e) => write!(f, "no usable graphics card: {e}"),
            Self::NoDevice(e) => write!(f, "the graphics card could not be opened: {e}"),
            Self::Read(e) => write!(f, "reading from the graphics card failed: {e}"),
        }
    }
}
impl std::error::Error for GpuError {}

/// The graphics card. Cloning gives another handle to the same one.
#[derive(Clone, Debug)]
pub struct Gpu {
    /// Makes buffers and pipelines.
    pub device: wgpu::Device,
    /// Takes work.
    pub queue: wgpu::Queue,
    pub(crate) meter: Arc<Meter>,
}
impl Gpu {
    /// Works on a device that somebody else made, such as the window.
    #[must_use]
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device,
            queue,
            meter: Arc::default(),
        }
    }

    /// Opens the fastest card, or a software driver where there is none, and says its name.
    ///
    /// # Errors
    ///
    /// When there is neither, or the driver refuses.
    pub fn headless() -> Result<(Self, String), GpuError> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(
                wgpu::InstanceDescriptor::new_without_display_handle_from_env(),
            );
            let mut options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::from_env()
                    .unwrap_or(wgpu::PowerPreference::HighPerformance),
                ..Default::default()
            };
            let adapter = match instance.request_adapter(&options).await {
                Ok(adapter) => adapter,
                Err(first) => {
                    options.force_fallback_adapter = true;
                    let second = instance.request_adapter(&options).await;
                    second.map_err(|_| GpuError::NoAdapter(first))?
                }
            };
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some("vfx"),
                    required_features: adapter.features() & wgpu::Features::TIMESTAMP_QUERY,
                    required_limits: adapter.limits(),
                    ..Default::default()
                })
                .await
                .map_err(GpuError::NoDevice)?;
            let info = adapter.get_info();
            let name = format!("{} ({:?})", info.name, info.backend);
            Ok((Self::new(device, queue), name))
        })
    }

    /// A buffer for so many numbers of 32 bits, with zeros in it.
    #[must_use]
    pub fn buffer(&self, label: &str, len: u32, extra: Usage) -> wgpu::Buffer {
        let size = u64::from(len.max(1)) * 4;
        self.meter.made(label, size);
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC | extra,
            mapped_at_creation: false,
        })
    }

    /// A buffer with these numbers.
    #[must_use]
    pub fn upload(&self, label: &str, data: &[u32], extra: Usage) -> wgpu::Buffer {
        let buffer = self.buffer(label, data.len() as u32, extra);
        self.queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(data));
        buffer
    }

    /// Waits for the card and reads a buffer. For tests, measuring and exports: while an
    /// effect plays, nothing may wait.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn read(&self, buffer: &wgpu::Buffer) -> Result<Vec<u32>, GpuError> {
        self.read_first(buffer, (buffer.size() / 4) as u32)
    }
    /// The same for so many numbers at its beginning.
    ///
    /// # Errors
    ///
    /// When the card is gone.
    pub fn read_first(&self, buffer: &wgpu::Buffer, words: u32) -> Result<Vec<u32>, GpuError> {
        let size = buffer.size().min(u64::from(words) * 4);
        if size == 0 {
            return Ok(Vec::new());
        }
        let copy = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read back"),
            size,
            usage: Usage::MAP_READ | Usage::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &copy, 0, size);
        self.queue.submit([encoder.finish()]);
        let (send, answer) = std::sync::mpsc::channel();
        copy.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            // Nobody listens any more if waiting failed.
            let _ = send.send(r);
        });
        let failed = |e: &dyn fmt::Display| GpuError::Read(e.to_string());
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| failed(&e))?;
        answer
            .recv()
            .map_err(|e| failed(&e))?
            .map_err(|e| failed(&e))?;
        let bytes = copy.slice(..).get_mapped_range().map_err(|e| failed(&e))?;
        Ok(bytemuck::pod_collect_to_vec(&bytes))
    }
}
