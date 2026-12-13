//! Creation paths only. Do not poll scopes while recording warmed frames.
fn validate(w: u32, h: u32, limit: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w.max(h) > limit {
        Err(format!("invalid texture {w}x{h} (device limit {limit})"))
    } else {
        Ok(())
    }
}
pub fn create_texture(
    device: &wgpu::Device,
    desc: &wgpu::TextureDescriptor<'_>,
) -> Result<wgpu::Texture, String> {
    validate(
        desc.size.width,
        desc.size.height,
        device.limits().max_texture_dimension_2d,
    )?;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let texture = device.create_texture(desc);
    if let Some(err) = pollster::block_on(scope.pop()) {
        return Err(err.to_string());
    }
    Ok(texture)
}
#[test]
fn rgba_texture_rejects_device_limit_plus_one() {
    assert!(validate(4097, 1, 4096).is_err());
}
#[test]
fn rgba_texture_accepts_exact_device_limit() {
    assert!(validate(4096, 1, 4096).is_ok());
}
