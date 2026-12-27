//! Integer nominal-tick time and shared motion errors.
pub(crate) const UNITS: u64 = 65_536;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Motion error enumeration.
pub enum MotionError {
    /// Invalid value variant.
    InvalidValue,
    /// Capacity variant.
    Capacity,
    /// Overflow variant.
    Overflow,
    /// Invalid handle variant.
    InvalidHandle,
    /// Invalid state variant.
    InvalidState,
    /// Invalid clip variant.
    InvalidClip,
}
impl std::fmt::Display for MotionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for MotionError {}
pub(crate) fn duration(seconds: f32) -> Result<u64, MotionError> {
    if !seconds.is_finite() || seconds < 0. {
        return Err(MotionError::InvalidValue);
    }
    let units = (f64::from(seconds) * 60. * UNITS as f64).ceil();
    if units >= u64::MAX as f64 {
        return Err(MotionError::Overflow);
    }
    Ok(units as u64)
}
#[derive(Default)]
pub(crate) struct MotionClock {
    remainder: f64,
}
impl MotionClock {
    pub fn advance(&mut self, dt: f32) -> u64 {
        if !dt.is_finite() || dt <= 0. {
            return 0;
        }
        let nominal = f64::from(dt) / f64::from(mp_core::FIXED_TIMESTEP_SECS as f32);
        let units = nominal * UNITS as f64 + self.remainder;
        let whole = units.floor();
        self.remainder = units - whole;
        whole as u64
    }
}
