//! Portable, zero-dependency math, scales, chords, and PRNG for synthesis.

/// Exact 12-tone equal-temperament semitone ratios `2^(k/12)` for `k = 0..12`.
const SEMITONE_RATIOS: [f32; 12] = [
    1.0,
    1.059_463_1,
    1.122_462,
    1.189_207_1,
    1.259_921,
    1.334_839_8,
    core::f32::consts::SQRT_2,
    1.498_307_1,
    1.587_401,
    1.681_792_9,
    1.781_797_4,
    1.887_748_6,
];

/// Portable sine using range reduction and a 7th-order odd polynomial.
/// Produces bit-identical results across platforms without libm/std variance.
#[inline]
pub fn sin_rad_portable(angle_rad: f64) -> f32 {
    if !angle_rad.is_finite() {
        return 0.0;
    }
    const TAU: f64 = core::f64::consts::TAU;
    const PI: f64 = core::f64::consts::PI;
    const HALF_PI: f64 = core::f64::consts::FRAC_PI_2;
    let mut x = angle_rad.rem_euclid(TAU);
    if x > PI {
        x -= TAU;
    }
    if x > HALF_PI {
        x = PI - x;
    } else if x < -HALF_PI {
        x = -PI - x;
    }
    let x2 = x * x;
    let poly = x * (1.0 + x2 * (-1.0 / 6.0 + x2 * (1.0 / 120.0 + x2 * (-1.0 / 5040.0))));
    poly.clamp(-1.0, 1.0) as f32
}

/// Converts a semitone offset into a frequency ratio `2^(semitones/12)`.
#[inline]
pub fn semitone_ratio(semitones: f32) -> f32 {
    if !semitones.is_finite() {
        return 1.0;
    }
    let clamped = semitones.clamp(-96.0, 96.0);
    let whole = clamped.floor() as i32;
    let frac = clamped - whole as f32;
    let octave = whole.div_euclid(12);
    let semi = whole.rem_euclid(12) as usize;
    let next_semi = (semi + 1) % 12;
    let next_oct = if semi == 11 { octave + 1 } else { octave };
    let lo = SEMITONE_RATIOS[semi] * pow2_i32(octave);
    let hi = SEMITONE_RATIOS[next_semi] * pow2_i32(next_oct);
    lo + (hi - lo) * frac
}

#[inline]
fn pow2_i32(exp: i32) -> f32 {
    let mut val = 1.0_f32;
    if exp >= 0 {
        for _ in 0..exp.min(16) {
            val *= 2.0;
        }
    } else {
        for _ in 0..(-exp).min(16) {
            val *= 0.5;
        }
    }
    val
}

/// Converts a MIDI note number (`0..=127`, A4 = 69) to frequency in Hz.
#[inline]
pub fn midi_to_hz(midi: u8) -> f32 {
    let note = midi.min(127) as f32;
    440.0 * semitone_ratio(note - 69.0)
}

/// Musical scales used for procedural melody and combo pitch ladders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scale {
    #[default]
    /// Major variant.
    Major,
    /// Minor variant.
    Minor,
    /// Pentatonic major variant.
    PentatonicMajor,
    /// Pentatonic minor variant.
    PentatonicMinor,
    /// Dorian variant.
    Dorian,
    /// Chromatic variant.
    Chromatic,
}

impl Scale {
    /// Semitone intervals within a single octave.
    pub fn intervals(self) -> &'static [i32] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::PentatonicMajor => &[0, 2, 4, 7, 9],
            Self::PentatonicMinor => &[0, 3, 5, 7, 10],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        }
    }
}

/// Returns the MIDI note for `degree` steps above `root` inside `scale`.
pub fn scale_midi(root: u8, scale: Scale, degree: i32) -> u8 {
    let iv = scale.intervals();
    let len = iv.len() as i32;
    let oct = degree.div_euclid(len);
    let idx = degree.rem_euclid(len) as usize;
    let semi = oct.saturating_mul(12).saturating_add(iv[idx]);
    i32::from(root).saturating_add(semi).clamp(0, 127) as u8
}

/// Common chord voicings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chord {
    #[default]
    /// Major variant.
    Major,
    /// Minor variant.
    Minor,
    /// Seventh variant.
    Seventh,
    /// Sus4 variant.
    Sus4,
}

/// Writes up to 4 MIDI notes of `chord` rooted at `root` into `out` and returns the count.
pub fn chord_midi(root: u8, chord: Chord, out: &mut [u8; 4]) -> usize {
    let (intervals, count): ([i32; 4], usize) = match chord {
        Chord::Major => ([0, 4, 7, 0], 3),
        Chord::Minor => ([0, 3, 7, 0], 3),
        Chord::Seventh => ([0, 4, 7, 10], 4),
        Chord::Sus4 => ([0, 5, 7, 0], 3),
    };
    for (dst, iv) in out.iter_mut().zip(intervals.iter()).take(count) {
        *dst = i32::from(root).saturating_add(*iv).clamp(0, 127) as u8;
    }
    count
}

/// Deterministic splitmix64 PRNG step returning a new state and sample in `[-1.0, 1.0]`.
#[inline]
pub fn next_noise_sample(state: &mut u64) -> f32 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let unit = ((z >> 40) as u32) as f32 / ((1u32 << 24) as f32);
    (unit * 2.0 - 1.0).clamp(-1.0, 1.0)
}

/// Derives a deterministic seed variation from a base seed and tag.
#[inline]
pub fn mix_seed(seed: u64, tag: u64) -> u64 {
    let mut s = seed ^ tag.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let _ = next_noise_sample(&mut s);
    s
}
