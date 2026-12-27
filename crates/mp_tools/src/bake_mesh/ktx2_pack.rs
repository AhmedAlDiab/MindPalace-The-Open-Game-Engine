//! Host-only Basis Universal compression and KTX2 v2 container writer.

use basis_universal::{BasisTextureFormat, ColorSpace, Compressor, CompressorParams};

/// Encoded texture artifact emitted by `mp bake mesh --ktx2`.
#[derive(Clone, Debug)]
pub struct PackedTexture {
    /// Bytes.
    pub bytes: Vec<u8>,
    /// Format label.
    pub format_label: String,
    /// Extension.
    pub extension: &'static str,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Mips.
    pub mips: u32,
}

/// Encode RGBA8 pixels into a Basis Universal `.basis` supercompressed stream
/// (when `use_basis` is true and dimensions are `>= 4x4`) or a spec-compliant
/// uncompressed `R8G8B8A8_SRGB` KTX2 v2 container validated with `ktx2::Reader`.
pub fn pack_texture(
    rgba: &[u8],
    width: u32,
    height: u32,
    use_basis: bool,
) -> Result<PackedTexture, String> {
    if width == 0 || height == 0 {
        return Err("texture dimensions must be non-zero".to_owned());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "texture size overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "texture RGBA byte length {} does not match {width}x{height}x4 ({expected})",
            rgba.len()
        ));
    }

    if use_basis && width >= 4 && height >= 4 {
        let mut params = CompressorParams::new();
        params.set_basis_format(BasisTextureFormat::UASTC4x4);
        params.set_color_space(ColorSpace::Srgb);
        params.set_generate_mipmaps(false);
        let mut src = params.source_image_mut(0);
        src.init(rgba, width, height, 4);

        let mut compressor = Compressor::new(1);
        // SAFETY: `params` is fully initialized with valid RGBA8 pixels matching
        // `width * height * 4` bytes and lives across `init` + `process`.
        let ok = unsafe { compressor.init(&params) };
        if !ok {
            return Err("basis-universal compressor init failed".to_owned());
        }
        // SAFETY: `compressor.init` succeeded above.
        unsafe { compressor.process() }
            .map_err(|e| format!("basis-universal compression failed: {e:?}"))?;
        let bytes = compressor.basis_file().to_vec();
        return Ok(PackedTexture {
            bytes,
            format_label: "basis-uastc".to_owned(),
            extension: "basis",
            width,
            height,
            mips: 1,
        });
    }

    let bytes = encode_rgba8_ktx2(rgba, width, height)?;
    ktx2::Reader::new(&bytes).map_err(|e| format!("generated KTX2 failed validation: {e:?}"))?;
    Ok(PackedTexture {
        bytes,
        format_label: "ktx2-rgba8-srgb".to_owned(),
        extension: "ktx2",
        width,
        height,
        mips: 1,
    })
}

/// Write a minimal spec-compliant KTX2 v2 container carrying a single
/// uncompressed `VK_FORMAT_R8G8B8A8_SRGB` (`43`) mip level.
pub fn encode_rgba8_ktx2(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    const KTX2_MAGIC: [u8; 12] = [
        0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
    ];
    const VK_FORMAT_R8G8B8A8_SRGB: u32 = 43;
    const HEADER_BYTES: usize = 80;
    const LEVEL_INDEX_BYTES: usize = 24;
    const DFD_BYTES: usize = 4 + 24; // dfdTotalSize + basic DFD header (zero samples)

    let dfd_offset = (HEADER_BYTES + LEVEL_INDEX_BYTES) as u32;
    let level_offset = (HEADER_BYTES + LEVEL_INDEX_BYTES + DFD_BYTES) as u64;
    let level_len = rgba.len() as u64;

    let mut out = Vec::with_capacity(level_offset as usize + rgba.len());
    out.extend_from_slice(&KTX2_MAGIC);
    out.extend_from_slice(&VK_FORMAT_R8G8B8A8_SRGB.to_le_bytes()); // vkFormat
    out.extend_from_slice(&1u32.to_le_bytes()); // typeSize
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // pixelDepth
    out.extend_from_slice(&0u32.to_le_bytes()); // layerCount
    out.extend_from_slice(&1u32.to_le_bytes()); // faceCount
    out.extend_from_slice(&1u32.to_le_bytes()); // levelCount
    out.extend_from_slice(&0u32.to_le_bytes()); // supercompressionScheme = None
    // Index block (32 bytes): dfdOffset, dfdLength, kvdOffset, kvdLength, sgdOffset, sgdLength
    out.extend_from_slice(&dfd_offset.to_le_bytes());
    out.extend_from_slice(&(DFD_BYTES as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    // Level index[0] (24 bytes): byteOffset, byteLength, uncompressedByteLength
    out.extend_from_slice(&level_offset.to_le_bytes());
    out.extend_from_slice(&level_len.to_le_bytes());
    out.extend_from_slice(&level_len.to_le_bytes());
    // Minimal KTX2 basic DFD (28 bytes)
    out.extend_from_slice(&(DFD_BYTES as u32).to_le_bytes()); // dfdTotalSize
    out.extend_from_slice(&0u16.to_le_bytes()); // vendorId
    out.extend_from_slice(&0u16.to_le_bytes()); // descriptorType (BASICFORMAT)
    out.extend_from_slice(&2u16.to_le_bytes()); // versionNumber = 2
    out.extend_from_slice(&24u16.to_le_bytes()); // descriptorBlockSize
    out.extend_from_slice(&[1, 0, 2, 0]); // colorModel=RGBSDA, primaries=0, transfer=SRGB, flags=0
    out.extend_from_slice(&[0, 0, 0, 0]); // texelBlockDimension (1x1x1x1 stored as n-1)
    out.extend_from_slice(&[0u8; 8]); // bytesPlane[0..8]
    out.extend_from_slice(rgba);
    Ok(out)
}
