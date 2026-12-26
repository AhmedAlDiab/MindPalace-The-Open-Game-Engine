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

/// Create a WebGL2-only browser instance.
pub(super) fn browser_instance_webgl2() -> wgpu::Instance {
    wgpu::Instance::new(browser_descriptor(wgpu::Backends::GL))
}

/// Create the browser instance for the requested backend and report whether WebGPU is active.
pub(super) async fn browser_instance(backend: BrowserBackend) -> (wgpu::Instance, bool) {
    match backend {
        BrowserBackend::WebGl2 => (browser_instance_webgl2(), false),
        BrowserBackend::WebGpu => {
            let supported = wgpu::util::is_browser_webgpu_supported().await;
            let instance = wgpu::Instance::new(browser_descriptor(wgpu::Backends::BROWSER_WEBGPU));
            (instance, supported)
        }
        BrowserBackend::Auto => {
            if wgpu::util::is_browser_webgpu_supported().await {
                let instance =
                    wgpu::Instance::new(browser_descriptor(wgpu::Backends::BROWSER_WEBGPU));
                (instance, true)
            } else {
                (browser_instance_webgl2(), false)
            }
        }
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

        if requested == BrowserBackend::WebGpu && !self.browser_webgpu_active {
            return Err(RenderError::BackendUnavailable(
                "requested webgpu but browser WebGPU adapter is unavailable".into(),
            ));
        }

        if self.browser_webgpu_active {
            let webgpu_gpu = if self.gpu.is_none() {
                match GpuContext::request_async(&self.instance, None).await {
                    Ok(gpu) => Some(gpu),
                    Err(error) => {
                        if crate::should_fallback_to_webgl2(requested, true) {
                            log::warn!(
                                "WebGPU initialization failed under auto backend ({error}); falling back to WebGL2"
                            );
                            self.instance = browser_instance_webgl2();
                            self.browser_webgpu_active = false;
                            self.gpu = None;
                            self.surface = None;
                            self.pipelines.clear();
                            None
                        } else {
                            return Err(error);
                        }
                    }
                }
            } else {
                None
            };

            if self.browser_webgpu_active {
                let Some(gpu) = webgpu_gpu.as_ref().or(self.gpu.as_ref()) else {
                    return Err(RenderError::DeviceRequest(
                        "GPU context missing after WebGPU request".into(),
                    ));
                };
                let info = gpu.adapter.get_info();
                if !crate::browser_backend_matches(requested, info.backend) {
                    return Err(RenderError::BackendUnavailable(format!(
                        "requested {} but adapter backend is {:?}",
                        requested.as_str(),
                        info.backend
                    )));
                }
                let surface = self
                    .instance
                    .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
                    .map_err(|error| RenderError::SurfaceCreation(format!("{error:?}")))?;
                let had_gpu = self.gpu.is_some();
                if let Some(gpu) = webgpu_gpu {
                    self.backend = Some(crate::WgpuBackend::new(gpu.clone()));
                    self.gpu = Some(gpu);
                }
                return match self.attach_surface(surface, width, height) {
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
                };
            }
        }

        let surface = self
            .instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|error| RenderError::SurfaceCreation(format!("{error:?}")))?;
        let new_gpu = if self.gpu.is_none() {
            Some(GpuContext::request_async(&self.instance, Some(&surface)).await?)
        } else {
            None
        };
        let Some(gpu) = new_gpu.as_ref().or(self.gpu.as_ref()) else {
            return Err(RenderError::DeviceRequest(
                "GPU context missing after WebGL2 request".into(),
            ));
        };
        let info = gpu.adapter.get_info();
        if !crate::browser_backend_matches(requested, info.backend) {
            return Err(RenderError::BackendUnavailable(format!(
                "requested {} but adapter backend is {:?}",
                requested.as_str(),
                info.backend
            )));
        }
        let had_gpu = self.gpu.is_some();
        if let Some(gpu) = new_gpu {
            self.backend = Some(crate::WgpuBackend::new(gpu.clone()));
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
