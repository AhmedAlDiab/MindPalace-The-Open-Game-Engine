//! Optional skin, morph-target, and animation section parsers for `MPM2`.

use crate::animation::{AnimationChannel3D, AnimationClip3D, ChannelPath3D, Interpolation3D};
use crate::morph::MorphTarget3D;
use crate::skinning::{Joint3D, Skeleton3D, SkinVertex3D};

pub(super) fn parse_skin(b: &[u8]) -> Result<(Skeleton3D, Vec<SkinVertex3D>), String> {
    let jcount = read_u32(b, 0)? as usize;
    let vcount = read_u32(b, 4)? as usize;
    let mut off = 8usize;
    let mut joints = Vec::with_capacity(jcount);
    for _ in 0..jcount {
        let parent = i16::from_le_bytes([b[off], b[off + 1]]);
        off += 4;
        let mut ibm = [[0.0f32; 4]; 4];
        for col in &mut ibm {
            for f in col {
                *f = read_f32(b, off)?;
                off += 4;
            }
        }
        let rt = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
        ];
        off += 12;
        let rr = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
            read_f32(b, off + 12)?,
        ];
        off += 16;
        let rs = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
        ];
        off += 12;
        joints.push(Joint3D {
            parent,
            inverse_bind: ibm,
            rest_translation: rt,
            rest_rotation: rr,
            rest_scale: rs,
        });
    }
    let mut raw_j = Vec::with_capacity(vcount);
    for _ in 0..vcount {
        let j = [
            read_u16(b, off)?,
            read_u16(b, off + 2)?,
            read_u16(b, off + 4)?,
            read_u16(b, off + 6)?,
        ];
        off += 8;
        raw_j.push(j);
    }
    let mut skin_verts = Vec::with_capacity(vcount);
    for j in raw_j {
        let w = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
            read_f32(b, off + 12)?,
        ];
        off += 16;
        skin_verts.push(SkinVertex3D {
            joints: [j[0] as u32, j[1] as u32, j[2] as u32, j[3] as u32],
            weights: w,
        });
    }
    Ok((Skeleton3D { joints }, skin_verts))
}

pub(super) fn parse_morphs(b: &[u8]) -> Result<Vec<MorphTarget3D>, String> {
    let mcount = read_u32(b, 0)? as usize;
    let vcount = read_u32(b, 4)? as usize;
    let mut off = 8usize;
    let mut out = Vec::with_capacity(mcount);
    for _ in 0..mcount {
        let mut pd = Vec::with_capacity(vcount);
        for _ in 0..vcount {
            pd.push([
                read_f32(b, off)?,
                read_f32(b, off + 4)?,
                read_f32(b, off + 8)?,
            ]);
            off += 12;
        }
        let mut nd = Vec::with_capacity(vcount);
        for _ in 0..vcount {
            nd.push([
                read_f32(b, off)?,
                read_f32(b, off + 4)?,
                read_f32(b, off + 8)?,
            ]);
            off += 12;
        }
        out.push(MorphTarget3D {
            position_deltas: pd,
            normal_deltas: nd,
        });
    }
    Ok(out)
}

pub(super) fn parse_animations(b: &[u8]) -> Result<Vec<AnimationClip3D>, String> {
    let ccount = read_u32(b, 0)? as usize;
    let mut off = 4usize;
    let mut clips = Vec::with_capacity(ccount);
    for _ in 0..ccount {
        let nlen = read_u32(b, off)? as usize;
        off += 4;
        let name = core::str::from_utf8(b.get(off..off + nlen).ok_or("anim name truncated")?)
            .map_err(|_| "invalid anim name utf8")?
            .to_owned();
        off += nlen;
        let duration_secs = read_f32(b, off)?;
        let ch_count = read_u32(b, off + 4)? as usize;
        off += 8;
        let mut channels = Vec::with_capacity(ch_count);
        for _ in 0..ch_count {
            let target_index = read_u16(b, off)?;
            let path = ChannelPath3D::from_u8(b[off + 2])?;
            let interpolation = Interpolation3D::from_u8(b[off + 3])?;
            let tcount = read_u32(b, off + 4)? as usize;
            let vcount = read_u32(b, off + 8)? as usize;
            off += 12;
            let mut times = Vec::with_capacity(tcount);
            for _ in 0..tcount {
                times.push(read_f32(b, off)?);
                off += 4;
            }
            let mut values = Vec::with_capacity(vcount);
            for _ in 0..vcount {
                values.push(read_f32(b, off)?);
                off += 4;
            }
            channels.push(AnimationChannel3D {
                target_index,
                path,
                interpolation,
                times,
                values,
            });
        }
        clips.push(AnimationClip3D {
            name,
            duration_secs,
            channels,
        });
    }
    Ok(clips)
}

pub(super) fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b.get(off..off + 2).ok_or("MPM2 truncated")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or("MPM2 truncated")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(super) fn read_f32(b: &[u8], off: usize) -> Result<f32, String> {
    let v = f32::from_bits(read_u32(b, off)?);
    if !v.is_finite() {
        return Err("MPM2 contains non-finite float".to_owned());
    }
    Ok(v)
}
