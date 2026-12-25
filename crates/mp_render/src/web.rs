//! Browser WebGPU/WebGL2 instance and owned canvas surface initialization.

use crate::{BrowserBackend, GpuContext, RenderError, RenderManager};

fn browser_descriptor(backends: wgpu::Backends) -> wgpu::InstanceDescriptor {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    desc
}

/// Synchronous fallback used by `RenderManager::new` on wasm.
pub(super) fn browser_instance_sync() -> wgpu::Instance {
    wgpu::Instance::new(browser_descriptor(
        wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL,
    ))
}

/// Create the browser instance for the requested backend.
pub(super) async fn browser_instance(backend: BrowserBackend) -> wgpu::Instance {
    match backend {
        BrowserBackend::WebGl2 => wgpu::Instance::new(browser_descriptor(wgpu::Backends::GL)),
        BrowserBackend::Auto | BrowserBackend::WebGpu => {
            let desc = browser_descriptor(wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL);
            wgpu::util::new_instance_with_webgpu_detection(desc).await
        }
    }
}

fn backend_matches(requested: BrowserBackend, actual: wgpu::Backend) -> bool {
    match requested {
        BrowserBackend::Auto => matches!(actual, wgpu::Backend::BrowserWebGpu | wgpu::Backend::Gl),
        BrowserBackend::WebGpu => actual == wgpu::Backend::BrowserWebGpu,
        BrowserBackend::WebGl2 => actual == wgpu::Backend::Gl,
    }
}

impl RenderManager {
    /// Attach an owned browser canvas, requesting a device if needed and
    /// enforcing the requested backend against the acquired adapter.
    /// Zero dimensions are clamped to one physical pixel.
    pub async fn init_canvas(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        let requested = self.browser_backend;
        self.surface = None;
        let surface = self
            .instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|error| RenderError::SurfaceCreation(format!("{error:?}")))?;
        let new_gpu = if self.gpu.is_none() {
            Some(GpuContext::request_async(&self.instance, Some(&surface)).await?)
        } else {
            None
        };
        let info = new_gpu
            .as_ref()
            .or(self.gpu.as_ref())
            .expect("gpu present after request")
            .adapter
            .get_info();
        if !backend_matches(requested, info.backend) {
            return Err(RenderError::BackendUnavailable(format!(
                "requested {} but adapter backend is {:?}",
                requested.as_str(),
                info.backend
            )));
        }
        let had_gpu = self.gpu.is_some();
        if let Some(gpu) = new_gpu {
            self.gpu = Some(gpu);
        }
        match self.attach_surface(surface, width, height) {
            Ok(()) => {
                log::info!(
                    "browser backend selected: requested={} actual={:?}",
                    requested.as_str(),
                    info.backend
                );
                Ok(())
            }
            Err(error) => {
                if !had_gpu {
                    self.gpu = None;
                }
                Err(error)
            }
        }
    }
}
