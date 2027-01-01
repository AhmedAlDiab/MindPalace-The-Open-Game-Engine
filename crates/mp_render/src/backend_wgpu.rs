//! Concrete `wgpu` implementation of [`GpuBackend`] and `AsyncGpuBackend`.

use std::future::Future;
use std::num::NonZeroU32;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};

use crate::backend::GpuBackend;
use crate::backend_wgpu_convert as conv;
use crate::backend_wgpu_encode::encode_pass;
use crate::command_list::CommandList;
use crate::handles::{
    BindGroupId, BindGroupLayoutId, BufferId, PipelineId, RenderTargetId, SamplerId, SlotArena,
    TextureId,
};
use crate::types::{
    BackendLimits, BindGroupEntryDesc, BindGroupLayoutEntryDesc, BindingType, BufferDesc,
    FormatFeatures, PipelineDesc, RenderTargetDesc, RenderTargetInfo, SamplerDesc, TextureDesc,
    TextureFormat, TextureUsage,
};
use crate::{GpuContext, RenderError};

#[cfg(not(target_arch = "wasm32"))]
type ValidationFuture = Pin<Box<dyn Future<Output = Option<wgpu::Error>> + Send>>;
#[cfg(target_arch = "wasm32")]
type ValidationFuture = Pin<Box<dyn Future<Output = Option<wgpu::Error>>>>;

pub(crate) struct WgpuTexture {
    pub(crate) texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) format: TextureFormat,
}

pub(crate) fn packed_texture_layout(
    format: TextureFormat,
    width: u32,
    height: u32,
) -> Result<(u32, usize), RenderError> {
    if format.is_compressed() {
        let block_bytes = match format {
            TextureFormat::Etc2Rgb8Unorm | TextureFormat::Etc2Rgb8UnormSrgb => 8u32,
            _ => 16u32,
        };
        let bpr = width
            .div_ceil(4)
            .checked_mul(block_bytes)
            .ok_or_else(|| RenderError::Readback("texture row stride overflow".into()))?;
        let rows = height.div_ceil(4) as usize;
        let expected = (bpr as usize)
            .checked_mul(rows)
            .ok_or_else(|| RenderError::Readback("texture byte length overflow".into()))?;
        return Ok((bpr, expected));
    }
    let bpp = format
        .bytes_per_pixel()
        .ok_or_else(|| RenderError::Readback(format!("format {format:?} is not row-writable")))?;
    let bpr = width
        .checked_mul(bpp)
        .ok_or_else(|| RenderError::Readback("texture row stride overflow".into()))?;
    let expected = (bpr as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| RenderError::Readback("texture byte length overflow".into()))?;
    Ok((bpr, expected))
}

pub(crate) struct WgpuTargetEntry {
    pub(crate) info: RenderTargetInfo,
    pub(crate) readable_by_shader: bool,
}

pub(crate) struct WgpuStore {
    pub(crate) arena_id: NonZeroU32,
    pub(crate) buffers: SlotArena<wgpu::Buffer>,
    pub(crate) textures: SlotArena<WgpuTexture>,
    pub(crate) samplers: SlotArena<wgpu::Sampler>,
    pub(crate) bgls: SlotArena<wgpu::BindGroupLayout>,
    pub(crate) bind_groups: SlotArena<wgpu::BindGroup>,
    pub(crate) pipelines: SlotArena<wgpu::RenderPipeline>,
    pub(crate) targets: SlotArena<WgpuTargetEntry>,
    pub(crate) surface_target: Option<RenderTargetId>,
    pending_checks: Vec<(TextureId, ValidationFuture)>,
    completed_checks: Vec<TextureId>,
}

impl WgpuStore {
    fn new(arena_id: NonZeroU32) -> Self {
        Self {
            arena_id,
            buffers: SlotArena::with_arena(arena_id),
            textures: SlotArena::with_arena(arena_id),
            samplers: SlotArena::with_arena(arena_id),
            bgls: SlotArena::with_arena(arena_id),
            bind_groups: SlotArena::with_arena(arena_id),
            pipelines: SlotArena::with_arena(arena_id),
            targets: SlotArena::with_arena(arena_id),
            surface_target: None,
            pending_checks: Vec::new(),
            completed_checks: Vec::new(),
        }
    }
}

/// Cloneable handle to a `wgpu` backend with encapsulated resource storage.
pub struct WgpuBackend {
    pub(crate) gpu: GpuContext,
    pub(crate) store: Arc<Mutex<WgpuStore>>,
    pub(crate) capture_surface_target: Option<RenderTargetId>,
}

impl Clone for WgpuBackend {
    fn clone(&self) -> Self {
        Self {
            gpu: self.gpu.clone(),
            store: Arc::clone(&self.store),
            capture_surface_target: None,
        }
    }
}

impl WgpuBackend {
    /// Create a new instance.
    pub fn new(gpu: GpuContext) -> Self {
        let arena_id = gpu.device_id();
        Self {
            gpu,
            #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
            store: Arc::new(Mutex::new(WgpuStore::new(arena_id))),
            capture_surface_target: None,
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// New headless.
    pub fn new_headless() -> Result<Self, RenderError> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let gpu = GpuContext::request(&instance, None)?;
        Ok(Self::new(gpu))
    }

    /// GPU.
    pub fn gpu(&self) -> &GpuContext {
        &self.gpu
    }

    /// Adapter info.
    pub fn adapter_info(&self) -> crate::types::AdapterInfo {
        let info = self.gpu.adapter.get_info();
        crate::types::AdapterInfo {
            name: info.name,
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: info.driver,
            driver_info: info.driver_info,
            vendor: info.vendor,
            device: info.device,
        }
    }

    /// Set surface target.
    pub fn set_surface_target(&mut self, target: Option<RenderTargetId>) {
        self.lock().surface_target = target;
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, WgpuStore> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn snapshot_bgls(
        &self,
        ids: &[BindGroupLayoutId],
    ) -> Result<Vec<wgpu::BindGroupLayout>, RenderError> {
        let store = self.lock();
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            let bgl = store
                .bgls
                .get(id.arena(), id.index(), id.generation())
                .ok_or_else(|| RenderError::Shader("invalid bind group layout handle".into()))?;
            out.push(bgl.clone());
        }
        Ok(out)
    }

    pub(crate) fn encode_command_list(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        surface_view: Option<(&wgpu::TextureView, TextureFormat)>,
        list: &CommandList,
    ) -> Result<(), RenderError> {
        let store = self.lock();
        // Validate every upload buffer handle before issuing any queue writes.
        for upload in list.uploads() {
            store
                .buffers
                .get(
                    upload.buffer.arena(),
                    upload.buffer.index(),
                    upload.buffer.generation(),
                )
                .ok_or_else(|| RenderError::Readback("invalid buffer handle in upload".into()))?;
        }
        for upload in list.uploads() {
            if let Some(buf) = store.buffers.get(
                upload.buffer.arena(),
                upload.buffer.index(),
                upload.buffer.generation(),
            ) {
                self.gpu
                    .queue
                    .write_buffer(buf, upload.dst_offset, list.upload_bytes(upload));
            }
        }
        for (pass_index, pass) in list.passes().iter().enumerate() {
            encode_pass(
                &store,
                encoder,
                surface_view,
                self.capture_surface_target,
                list,
                pass_index,
                pass,
            )?;
        }
        Ok(())
    }

    pub(crate) fn submit_with_surface(
        &mut self,
        list: &CommandList,
        surface_view: &wgpu::TextureView,
        surface_format: TextureFormat,
    ) -> Result<(), RenderError> {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-backend-encoder"),
            });
        self.encode_command_list(&mut encoder, Some((surface_view, surface_format)), list)?;
        self.gpu.queue.submit(Some(encoder.finish()));
        if let Err(error) = self.gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("wgpu poll failed: {error}");
        }
        Ok(())
    }
}

impl GpuBackend for WgpuBackend {
    fn limits(&self) -> BackendLimits {
        let l = self.gpu.device.limits();
        BackendLimits {
            max_texture_dimension_2d: l.max_texture_dimension_2d,
            max_buffer_size: l.max_buffer_size,
            min_uniform_buffer_offset_alignment: l.min_uniform_buffer_offset_alignment,
        }
    }

    fn format_features(&self, format: TextureFormat) -> FormatFeatures {
        let mut features = conv::from_wgpu_format_features(
            self.gpu
                .adapter
                .get_texture_format_features(conv::to_wgpu_format(format)),
        );
        // Only advertise compressed formats when the active device enabled them.
        let dev_features = self.gpu.device.features();
        let allowed = match format {
            TextureFormat::Bc7RgbaUnorm | TextureFormat::Bc7RgbaUnormSrgb => {
                dev_features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
            }
            TextureFormat::Etc2Rgb8Unorm | TextureFormat::Etc2Rgb8UnormSrgb => {
                dev_features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2)
            }
            TextureFormat::Astc4x4Unorm | TextureFormat::Astc4x4UnormSrgb => {
                dev_features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
            }
            _ => true,
        };
        if !allowed {
            features.texture_binding = false;
            features.filterable = false;
        }
        features
    }

    fn create_buffer(&mut self, desc: &BufferDesc<'_>) -> Result<BufferId, RenderError> {
        let buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(desc.label),
            size: desc.size.max(4),
            usage: conv::to_wgpu_buffer_usage(desc.usage),
            mapped_at_creation: false,
        });
        let store = &mut *self.lock();
        let (idx, generation) = store.buffers.insert(buffer);
        Ok(BufferId::new(store.arena_id, idx, generation))
    }

    fn destroy_buffer(&mut self, id: BufferId) {
        self.lock()
            .buffers
            .remove(id.arena(), id.index(), id.generation());
    }

    fn write_buffer_immediate(
        &self,
        id: BufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RenderError> {
        if data.is_empty() {
            return Ok(());
        }
        let store = self.lock();
        let buf = store
            .buffers
            .get(id.arena(), id.index(), id.generation())
            .ok_or_else(|| RenderError::Readback("invalid buffer handle".into()))?;
        self.gpu.queue.write_buffer(buf, offset, data);
        Ok(())
    }

    fn create_texture(&mut self, desc: &TextureDesc<'_>) -> Result<TextureId, RenderError> {
        let texture = crate::create_texture(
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
        .map_err(RenderError::Readback)?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut store = self.lock();
        let (idx, generation) = store.textures.insert(WgpuTexture {
            texture,
            view,
            format: desc.format,
        });
        Ok(TextureId::new(store.arena_id, idx, generation))
    }

    fn destroy_texture(&mut self, id: TextureId) {
        let mut store = self.lock();
        store.pending_checks.retain(|(tid, _)| *tid != id);
        store.completed_checks.retain(|tid| *tid != id);
        if let Some(entry) = store
            .textures
            .remove(id.arena(), id.index(), id.generation())
        {
            entry.texture.destroy();
        }
    }

    fn write_texture(
        &self,
        id: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RenderError> {
        let format = {
            let store = self.lock();
            store
                .textures
                .get(id.arena(), id.index(), id.generation())
                .ok_or_else(|| RenderError::Readback("invalid texture handle".into()))?
                .format
        };
        let (bpr, expected) = packed_texture_layout(format, width, height)?;
        if rgba.len() != expected {
            return Err(RenderError::Readback(format!(
                "texture upload size mismatch for {format:?} {width}x{height}: got {}, expected {expected}",
                rgba.len()
            )));
        }
        self.write_texture_mip(id, 0, width, height, bpr, rgba)
    }

    fn write_texture_mip(
        &self,
        id: TextureId,
        mip_level: u32,
        width: u32,
        height: u32,
        bytes_per_row: u32,
        data: &[u8],
    ) -> Result<(), RenderError> {
        if bytes_per_row == 0 {
            return Err(RenderError::Readback("bytes_per_row must be > 0".into()));
        }
        let store = self.lock();
        let tex = store
            .textures
            .get(id.arena(), id.index(), id.generation())
            .ok_or_else(|| RenderError::Readback("invalid texture handle".into()))?;
        if mip_level >= tex.texture.mip_level_count() {
            return Err(RenderError::Readback(format!(
                "mip level {mip_level} out of range (mip_level_count={})",
                tex.texture.mip_level_count()
            )));
        }
        self.gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex.texture,
                mip_level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    fn create_texture_pending_validation(
        &mut self,
        desc: &TextureDesc<'_>,
    ) -> Result<TextureId, RenderError> {
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        if desc.width == 0 || desc.height == 0 || desc.width.max(desc.height) > limit {
            return Err(RenderError::Readback(format!(
                "invalid texture {}x{} (device limit {limit})",
                desc.width, desc.height
            )));
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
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
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut fut: ValidationFuture = Box::pin(scope.pop());
        let mut store = self.lock();
        let (idx, generation) = store.textures.insert(WgpuTexture {
            texture,
            view,
            format: desc.format,
        });
        let id = TextureId::new(store.arena_id, idx, generation);
        match fut.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(Some(err)) => {
                if let Some(entry) = store
                    .textures
                    .remove(id.arena(), id.index(), id.generation())
                {
                    entry.texture.destroy();
                }
                Err(RenderError::Readback(err.to_string()))
            }
            Poll::Ready(None) => {
                if store.completed_checks.len() >= 64 {
                    store.completed_checks.remove(0);
                }
                store.completed_checks.push(id);
                Ok(id)
            }
            Poll::Pending => {
                store.pending_checks.push((id, fut));
                Ok(id)
            }
        }
    }

    fn poll_pending_texture_validation(&mut self, id: TextureId) -> Option<Result<(), String>> {
        let mut store = self.lock();
        if let Some(pos) = store.completed_checks.iter().position(|tid| *tid == id) {
            let _ = store.completed_checks.swap_remove(pos);
            return Some(Ok(()));
        }
        let pos = store
            .pending_checks
            .iter()
            .position(|(tid, _)| *tid == id)?;
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        match store.pending_checks[pos]
            .1
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
        {
            Poll::Pending => None,
            Poll::Ready(None) => {
                let _ = store.pending_checks.swap_remove(pos);
                Some(Ok(()))
            }
            Poll::Ready(Some(err)) => {
                let _ = store.pending_checks.swap_remove(pos);
                if let Some(entry) = store
                    .textures
                    .remove(id.arena(), id.index(), id.generation())
                {
                    entry.texture.destroy();
                }
                Some(Err(err.to_string()))
            }
        }
    }

    fn create_sampler(&mut self, desc: &SamplerDesc<'_>) -> Result<SamplerId, RenderError> {
        let sampler = self.gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(desc.label),
            address_mode_u: conv::to_wgpu_address_mode(desc.address_u),
            address_mode_v: conv::to_wgpu_address_mode(desc.address_v),
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: conv::to_wgpu_filter_mode(desc.mag_filter),
            min_filter: conv::to_wgpu_filter_mode(desc.min_filter),
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            compare: desc.compare.map(conv::to_wgpu_compare),
            ..Default::default()
        });
        let mut store = self.lock();
        let (idx, generation) = store.samplers.insert(sampler);
        Ok(SamplerId::new(store.arena_id, idx, generation))
    }

    fn destroy_sampler(&mut self, id: SamplerId) {
        self.lock()
            .samplers
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_bind_group_layout(
        &mut self,
        label: &str,
        entries: &[BindGroupLayoutEntryDesc],
    ) -> Result<BindGroupLayoutId, RenderError> {
        let wgpu_entries: Vec<wgpu::BindGroupLayoutEntry> = entries
            .iter()
            .map(|e| wgpu::BindGroupLayoutEntry {
                binding: e.binding,
                visibility: conv::to_wgpu_shader_stages(e.visibility),
                ty: match e.ty {
                    BindingType::UniformBuffer {
                        has_dynamic_offset,
                        min_binding_size,
                    } => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset,
                        min_binding_size: wgpu::BufferSize::new(min_binding_size),
                    },
                    BindingType::Texture2D { filterable } => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    BindingType::SamplerFiltering => {
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)
                    }
                    BindingType::TextureDepth2D => wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    BindingType::SamplerComparison => {
                        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)
                    }
                },
                count: None,
            })
            .collect();
        let layout = self
            .gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &wgpu_entries,
            });
        let mut store = self.lock();
        let (idx, generation) = store.bgls.insert(layout);
        Ok(BindGroupLayoutId::new(store.arena_id, idx, generation))
    }

    fn destroy_bind_group_layout(&mut self, id: BindGroupLayoutId) {
        self.lock()
            .bgls
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_bind_group(
        &mut self,
        label: &str,
        layout: BindGroupLayoutId,
        entries: &[BindGroupEntryDesc],
    ) -> Result<BindGroupId, RenderError> {
        let mut store = self.lock();
        let bgl = store
            .bgls
            .get(layout.arena(), layout.index(), layout.generation())
            .ok_or_else(|| RenderError::Readback("invalid bind group layout handle".into()))?;
        let mut wgpu_entries = Vec::with_capacity(entries.len());
        for entry in entries {
            let e = match *entry {
                BindGroupEntryDesc::Buffer {
                    binding,
                    buffer,
                    offset,
                    size,
                } => {
                    let buf = store
                        .buffers
                        .get(buffer.arena(), buffer.index(), buffer.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid buffer in bind group".into())
                        })?;
                    wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: buf,
                            offset,
                            size: wgpu::BufferSize::new(size),
                        }),
                    }
                }
                BindGroupEntryDesc::Texture { binding, texture } => {
                    let tex = store
                        .textures
                        .get(texture.arena(), texture.index(), texture.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid texture in bind group".into())
                        })?;
                    wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::TextureView(&tex.view),
                    }
                }
                BindGroupEntryDesc::Sampler { binding, sampler } => {
                    let samp = store
                        .samplers
                        .get(sampler.arena(), sampler.index(), sampler.generation())
                        .ok_or_else(|| {
                            RenderError::Readback("invalid sampler in bind group".into())
                        })?;
                    wgpu::BindGroupEntry {
                        binding,
                        resource: wgpu::BindingResource::Sampler(samp),
                    }
                }
            };
            wgpu_entries.push(e);
        }
        let bg = self
            .gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: bgl,
                entries: &wgpu_entries,
            });
        let (idx, generation) = store.bind_groups.insert(bg);
        Ok(BindGroupId::new(store.arena_id, idx, generation))
    }

    fn destroy_bind_group(&mut self, id: BindGroupId) {
        self.lock()
            .bind_groups
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_pipeline(&mut self, desc: &PipelineDesc<'_>) -> Result<PipelineId, RenderError> {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            use crate::backend::AsyncGpuBackend;
            pollster::block_on(self.create_pipeline_checked_async(desc))
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            let layouts = self.snapshot_bgls(desc.bind_group_layouts)?;
            let pipeline =
                crate::backend_wgpu_encode::build_wgpu_pipeline(&self.gpu.device, desc, &layouts);
            let mut store = self.lock();
            let (idx, generation) = store.pipelines.insert(pipeline);
            Ok(PipelineId::new(store.arena_id, idx, generation))
        }
    }

    fn destroy_pipeline(&mut self, id: PipelineId) {
        self.lock()
            .pipelines
            .remove(id.arena(), id.index(), id.generation());
    }

    fn create_render_target(
        &mut self,
        desc: &RenderTargetDesc<'_>,
    ) -> Result<RenderTargetInfo, RenderError> {
        let mut color_usage = TextureUsage::RENDER_ATTACHMENT;
        if desc.readable_by_shader {
            color_usage |= TextureUsage::TEXTURE_BINDING;
        }
        if desc.copy_src {
            color_usage |= TextureUsage::COPY_SRC;
        }
        let color_texture = self.create_texture(&TextureDesc {
            label: desc.label,
            width: desc.width.max(1),
            height: desc.height.max(1),
            format: desc.color_format,
            usage: color_usage,
            sample_count: desc.sample_count.max(1),
        })?;
        let depth_texture = match desc.depth_format {
            Some(df) => Some(
                self.create_texture(&TextureDesc {
                    label: desc.label,
                    width: desc.width.max(1),
                    height: desc.height.max(1),
                    format: df,
                    usage: TextureUsage::RENDER_ATTACHMENT,
                    sample_count: desc.sample_count.max(1),
                })
                .inspect_err(|_| self.destroy_texture(color_texture))?,
            ),
            None => None,
        };
        let mut store = self.lock();
        let arena_id = store.arena_id;
        let placeholder_id = RenderTargetId::new(arena_id, 0, NonZeroU32::MIN);
        let (idx, generation) = store.targets.insert(WgpuTargetEntry {
            info: RenderTargetInfo {
                id: placeholder_id,
                color_texture,
                depth_texture,
                width: desc.width.max(1),
                height: desc.height.max(1),
                color_format: desc.color_format,
                depth_format: desc.depth_format,
                sample_count: desc.sample_count.max(1),
            },
            readable_by_shader: desc.readable_by_shader,
        });
        let id = RenderTargetId::new(arena_id, idx, generation);
        if let Some(slot) = store.targets.get_mut(arena_id, idx, generation) {
            slot.info.id = id;
        }
        Ok(RenderTargetInfo {
            id,
            color_texture,
            depth_texture,
            width: desc.width.max(1),
            height: desc.height.max(1),
            color_format: desc.color_format,
            depth_format: desc.depth_format,
            sample_count: desc.sample_count.max(1),
        })
    }

    fn destroy_render_target(&mut self, id: RenderTargetId) {
        let entry = self
            .lock()
            .targets
            .remove(id.arena(), id.index(), id.generation());
        if let Some(entry) = entry {
            self.destroy_texture(entry.info.color_texture);
            if let Some(dt) = entry.info.depth_texture {
                self.destroy_texture(dt);
            }
        }
    }

    fn render_target_info(&self, id: RenderTargetId) -> Option<RenderTargetInfo> {
        self.lock()
            .targets
            .get(id.arena(), id.index(), id.generation())
            .map(|e| e.info)
    }

    fn render_target_is_readable(&self, id: RenderTargetId) -> bool {
        self.lock()
            .targets
            .get(id.arena(), id.index(), id.generation())
            .is_some_and(|e| e.readable_by_shader)
    }

    fn validate_wgsl(&self, label: &str, wgsl: &str) -> Result<(), RenderError> {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            use crate::backend::AsyncGpuBackend;
            pollster::block_on(self.validate_wgsl_async(label, wgsl))
        }
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            let _ = self
                .gpu
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(wgsl.into()),
                });
            Ok(())
        }
    }

    fn submit(&mut self, list: &CommandList) -> Result<(), RenderError> {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mp-backend-encoder"),
            });
        self.encode_command_list(&mut encoder, None, list)?;
        self.gpu.queue.submit(Some(encoder.finish()));
        if let Err(error) = self.gpu.device.poll(wgpu::PollType::Poll) {
            log::warn!("wgpu poll failed: {error}");
        }
        Ok(())
    }

    fn mark_depth_failed(&self) {
        self.gpu.mark_depth_failed();
    }

    fn take_depth_failed(&self) -> bool {
        self.gpu.take_depth_failed()
    }
}
