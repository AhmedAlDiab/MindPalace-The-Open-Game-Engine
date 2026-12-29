//! Lock-free `AsyncGpuBackend` implementation for [`WgpuBackend`].

use crate::RenderError;
use crate::backend::AsyncGpuBackend;
use crate::backend_wgpu::{WgpuBackend, WgpuTexture};
use crate::backend_wgpu_convert as conv;
use crate::backend_wgpu_encode::build_wgpu_pipeline;
use crate::handles::{PipelineId, TextureId};
use crate::types::{PipelineDesc, TextureDesc};

impl AsyncGpuBackend for WgpuBackend {
    async fn create_texture_checked_async(
        &mut self,
        desc: &TextureDesc<'_>,
        initial_rgba: Option<&[u8]>,
    ) -> Result<TextureId, RenderError> {
        let texture = crate::create_texture_checked_async(
            &self.gpu.device,
            &wgpu::TextureDescriptor {
                label: Some(desc.label),
                size: wgpu::Extent3d {
                    width: desc.width,
                    height: desc.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: desc.sample_count.max(1),
                dimension: wgpu::TextureDimension::D2,
                format: conv::to_wgpu_format(desc.format),
                usage: conv::to_wgpu_texture_usage(desc.usage),
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        )
        .await
        .map_err(RenderError::Readback)?;
        let scope = if let Some(rgba) = initial_rgba {
            let s = self
                .gpu
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            self.gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(desc.width * 4),
                    rows_per_image: Some(desc.height),
                },
                wgpu::Extent3d {
                    width: desc.width,
                    height: desc.height,
                    depth_or_array_layers: 1,
                },
            );
            Some(s)
        } else {
            None
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        if let Some(s) = scope
            && let Some(err) = s.pop().await
        {
            texture.destroy();
            return Err(RenderError::Readback(err.to_string()));
        }
        let mut store = self.lock();
        let (idx, generation) = store.textures.insert(WgpuTexture {
            texture,
            view,
            format: desc.format,
        });
        Ok(TextureId::new(store.arena_id, idx, generation))
    }

    async fn create_pipeline_checked_async(
        &mut self,
        desc: &PipelineDesc<'_>,
    ) -> Result<PipelineId, RenderError> {
        let layouts = self.snapshot_bgls(desc.bind_group_layouts)?;
        // No MutexGuard is held across any .await below.
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(desc.label),
                source: wgpu::ShaderSource::Wgsl(desc.wgsl.into()),
            });
        let pending = scope.pop();
        let compilation = module.get_compilation_info().await;
        let errors: Vec<String> = compilation
            .messages
            .iter()
            .filter(|m| m.message_type == wgpu::CompilationMessageType::Error)
            .map(|m| m.message.clone())
            .collect();
        let shader_err = pending.await;
        if !errors.is_empty() {
            return Err(RenderError::Shader(errors.join("\n")));
        }
        if let Some(err) = shader_err {
            return Err(RenderError::Shader(format!("{err:?}")));
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = build_wgpu_pipeline(&self.gpu.device, desc, &layouts);
        if let Some(err) = scope.pop().await {
            return Err(RenderError::Shader(format!("{err:?}")));
        }
        let mut store = self.lock();
        let (idx, generation) = store.pipelines.insert(pipeline);
        Ok(PipelineId::new(store.arena_id, idx, generation))
    }

    async fn validate_wgsl_async(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        let pending = scope.pop();
        let compilation = module.get_compilation_info().await;
        let errors: Vec<String> = compilation
            .messages
            .iter()
            .filter(|m| m.message_type == wgpu::CompilationMessageType::Error)
            .map(|m| m.message.clone())
            .collect();
        let shader_err = pending.await;
        if !errors.is_empty() {
            return Err(RenderError::Shader(errors.join("\n")));
        }
        if let Some(err) = shader_err {
            return Err(RenderError::Shader(format!("{err:?}")));
        }
        Ok(())
    }
}
