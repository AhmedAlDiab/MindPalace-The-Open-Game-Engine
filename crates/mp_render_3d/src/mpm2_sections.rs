//! Optional skin, morph-target, and animation section parsers for `MPM2`.

use crate::animation::{AnimationChannel3D, AnimationClip3D, ChannelPath3D, Interpolation3D};
use crate::morph::MorphTarget3D;
use crate::skinning::{Joint3D, MAX_SKIN_JOINTS, Skeleton3D, SkinVertex3D};

const MAX_EMPTY_MORPH_TARGETS: usize = 64;
const JOINT_RECORD_BYTES: usize = 4 + 64 + 12 + 16 + 12;

pub(super) fn parse_skin(b: &[u8]) -> Result<(Skeleton3D, Vec<SkinVertex3D>), String> {
    let jcount = read_u32(b, 0)? as usize;
    let vcount = read_u32(b, 4)? as usize;
    if jcount > MAX_SKIN_JOINTS {
        return Err(format!(
            "MPM2 skin joint count {jcount} exceeds MAX_SKIN_JOINTS ({MAX_SKIN_JOINTS})"
        ));
    }
    let joints_bytes = jcount
        .checked_mul(JOINT_RECORD_BYTES)
        .ok_or("MPM2 skin joint size overflow")?;
    let verts_bytes = vcount
        .checked_mul(8 + 16)
        .ok_or("MPM2 skin vertex size overflow")?;
    let required = 8usize
        .checked_add(joints_bytes)
        .and_then(|n| n.checked_add(verts_bytes))
        .ok_or("MPM2 skin section size overflow")?;
    if b.len() < required {
        return Err("MPM2 skin section truncated".to_owned());
    }

    let mut off = 8usize;
    let mut joints = Vec::with_capacity(jcount);
    for ji in 0..jcount {
        let parent = read_i16(b, off)?;
        if parent < -1 || (parent >= 0 && (parent as usize >= jcount || parent as usize == ji)) {
            return Err(format!(
                "MPM2 joint {ji} has invalid parent index {parent} (joints={jcount})"
            ));
        }
        off = off.checked_add(4).ok_or("MPM2 offset overflow")?;
        let mut ibm = [[0.0f32; 4]; 4];
        for col in &mut ibm {
            for f in col {
                *f = read_f32(b, off)?;
                off = off.checked_add(4).ok_or("MPM2 offset overflow")?;
            }
        }
        let rt = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
        ];
        off = off.checked_add(12).ok_or("MPM2 offset overflow")?;
        let rr = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
            read_f32(b, off + 12)?,
        ];
        off = off.checked_add(16).ok_or("MPM2 offset overflow")?;
        let rs = [
            read_f32(b, off)?,
            read_f32(b, off + 4)?,
            read_f32(b, off + 8)?,
        ];
        off = off.checked_add(12).ok_or("MPM2 offset overflow")?;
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
        if j.iter().any(|&idx| (idx as usize) >= jcount) {
            return Err("MPM2 skin vertex joint index out of bounds".to_owned());
        }
        off = off.checked_add(8).ok_or("MPM2 offset overflow")?;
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
        off = off.checked_add(16).ok_or("MPM2 offset overflow")?;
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
    if vcount == 0 && mcount > MAX_EMPTY_MORPH_TARGETS {
        return Err("MPM2 empty morph target count exceeds limit".to_owned());
    }
    let target_bytes = vcount
        .checked_mul(24)
        .ok_or("MPM2 morph target size overflow")?;
    let required = mcount
        .checked_mul(target_bytes)
        .and_then(|n| n.checked_add(8))
        .ok_or("MPM2 morph section size overflow")?;
    if b.len() < required {
        return Err("MPM2 morph section truncated".to_owned());
    }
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
            off = off.checked_add(12).ok_or("MPM2 offset overflow")?;
        }
        let mut nd = Vec::with_capacity(vcount);
        for _ in 0..vcount {
            nd.push([
                read_f32(b, off)?,
                read_f32(b, off + 4)?,
                read_f32(b, off + 8)?,
            ]);
            off = off.checked_add(12).ok_or("MPM2 offset overflow")?;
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
    if b.len().saturating_sub(4) / 12 < ccount {
        return Err("MPM2 animation clip count exceeds section size".to_owned());
    }
    let mut off = 4usize;
    let mut clips = Vec::with_capacity(ccount);
    for _ in 0..ccount {
        let nlen = read_u32(b, off)? as usize;
        off = off.checked_add(4).ok_or("MPM2 offset overflow")?;
        let name_end = off.checked_add(nlen).ok_or("anim name overflow")?;
        let name = core::str::from_utf8(b.get(off..name_end).ok_or("anim name truncated")?)
            .map_err(|_| "invalid anim name utf8")?
            .to_owned();
        off = name_end;
        let duration_secs = read_f32(b, off)?;
        let ch_count = read_u32(b, off.checked_add(4).ok_or("MPM2 offset overflow")?)? as usize;
        off = off.checked_add(8).ok_or("MPM2 offset overflow")?;
        if b.len().saturating_sub(off) / 12 < ch_count {
            return Err("MPM2 animation channel count exceeds section size".to_owned());
        }
        let mut channels = Vec::with_capacity(ch_count);
        for _ in 0..ch_count {
            let target_index = read_u16(b, off)?;
            let path = ChannelPath3D::from_u8(read_u8(b, off + 2)?)?;
            let interpolation = Interpolation3D::from_u8(read_u8(b, off + 3)?)?;
            let tcount = read_u32(b, off + 4)? as usize;
            let vcount = read_u32(b, off + 8)? as usize;
            off = off.checked_add(12).ok_or("MPM2 offset overflow")?;
            let data_floats = tcount
                .checked_add(vcount)
                .ok_or("MPM2 animation float count overflow")?;
            let data_bytes = data_floats
                .checked_mul(4)
                .ok_or("MPM2 animation byte count overflow")?;
            let end = off
                .checked_add(data_bytes)
                .ok_or("MPM2 animation offset overflow")?;
            if end > b.len() {
                return Err("MPM2 animation channel truncated".to_owned());
            }
            validate_channel_counts(path, interpolation, tcount, vcount)?;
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

fn validate_channel_counts(
    path: ChannelPath3D,
    interp: Interpolation3D,
    tcount: usize,
    vcount: usize,
) -> Result<(), String> {
    if tcount == 0 {
        return if vcount == 0 {
            Ok(())
        } else {
            Err("MPM2 animation channel has values without timestamps".to_owned())
        };
    }
    let mult = if interp == Interpolation3D::CubicSpline {
        3usize
    } else {
        1usize
    };
    let expected = match path {
        ChannelPath3D::Translation | ChannelPath3D::Scale => tcount
            .checked_mul(3)
            .and_then(|n| n.checked_mul(mult))
            .ok_or("MPM2 channel size overflow")?,
        ChannelPath3D::Rotation => tcount
            .checked_mul(4)
            .and_then(|n| n.checked_mul(mult))
            .ok_or("MPM2 channel size overflow")?,
        ChannelPath3D::MorphWeights => {
            let denom = tcount.checked_mul(mult).ok_or("MPM2 channel overflow")?;
            if !vcount.is_multiple_of(denom) {
                return Err("MPM2 morph channel value count not divisible by keyframes".to_owned());
            }
            return Ok(());
        }
    };
    if vcount != expected {
        return Err(format!(
            "MPM2 animation channel value count {vcount} does not match expected {expected}"
        ));
    }
    Ok(())
}

pub(super) fn read_u8(b: &[u8], off: usize) -> Result<u8, String> {
    b.get(off)
        .copied()
        .ok_or_else(|| "MPM2 truncated".to_owned())
}

pub(super) fn read_i16(b: &[u8], off: usize) -> Result<i16, String> {
    let end = off.checked_add(2).ok_or("MPM2 offset overflow")?;
    let s = b.get(off..end).ok_or("MPM2 truncated")?;
    Ok(i16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let end = off.checked_add(2).ok_or("MPM2 offset overflow")?;
    let s = b.get(off..end).ok_or("MPM2 truncated")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let end = off.checked_add(4).ok_or("MPM2 offset overflow")?;
    let s = b.get(off..end).ok_or("MPM2 truncated")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(super) fn read_f32(b: &[u8], off: usize) -> Result<f32, String> {
    let v = f32::from_bits(read_u32(b, off)?);
    if !v.is_finite() {
        return Err("MPM2 contains non-finite float".to_owned());
    }
    Ok(v)
}
