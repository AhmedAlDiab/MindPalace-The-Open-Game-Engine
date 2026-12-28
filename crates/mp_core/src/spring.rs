//! Portable scalar springs. Arithmetic order is part of the replay contract.
//! `Spring1d` and `crate::Spring2d` require fixed-tick dt for replay determinism;
//! never step them with variable frame dt.
#[derive(Clone, Copy, Debug, PartialEq)]
/// Spring config.
pub struct SpringConfig {
    /// Angular frequency.
    pub angular_frequency: f32,
    /// Damping ratio.
    pub damping_ratio: f32,
}
impl SpringConfig {
    /// Snappy.
    pub const fn snappy() -> Self {
        Self {
            angular_frequency: 30.,
            damping_ratio: 1.,
        }
    }
    /// Bouncy.
    pub const fn bouncy() -> Self {
        Self {
            angular_frequency: 18.,
            damping_ratio: 0.35,
        }
    }
    /// Critically damped.
    pub const fn critically_damped() -> Self {
        Self {
            angular_frequency: 18.,
            damping_ratio: 1.,
        }
    }
    /// Validate spring frequency and damping bounds.
    pub fn validate(&self) -> Result<(), SpringError> {
        if self.valid() {
            Ok(())
        } else {
            Err(SpringError::InvalidConfig)
        }
    }
    fn valid(self) -> bool {
        self.angular_frequency.is_finite()
            && self.angular_frequency > 0.
            && self.angular_frequency <= 1024.
            && self.damping_ratio.is_finite()
            && (0. ..=16.).contains(&self.damping_ratio)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Spring error enumeration.
pub enum SpringError {
    /// Invalid config variant.
    InvalidConfig,
    /// Non finite variant.
    NonFinite,
}
impl std::fmt::Display for SpringError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SpringError {}

pub(crate) fn canonical(value: f32) -> f32 {
    if value == 0. || value.is_subnormal() {
        0.
    } else {
        value
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
/// Spring1d.
pub struct Spring1d {
    position: f32,
    velocity: f32,
    target: f32,
    config: SpringConfig,
}
impl Spring1d {
    /// Create a new instance.
    pub fn new(position: f32, config: SpringConfig) -> Result<Self, SpringError> {
        if !config.valid() {
            return Err(SpringError::InvalidConfig);
        }
        if !position.is_finite() {
            return Err(SpringError::NonFinite);
        }
        let position = canonical(position);
        Ok(Self {
            position,
            velocity: 0.,
            target: position,
            config,
        })
    }
    /// Position.
    pub fn position(&self) -> f32 {
        self.position
    }
    /// Velocity.
    pub fn velocity(&self) -> f32 {
        self.velocity
    }
    /// Target.
    pub fn target(&self) -> f32 {
        self.target
    }
    /// Set target.
    pub fn set_target(&mut self, target: f32) -> bool {
        if !target.is_finite() {
            return false;
        }
        self.target = canonical(target);
        true
    }
    /// Impulse.
    pub fn impulse(&mut self, delta_velocity: f32) -> bool {
        let velocity = self.velocity + delta_velocity;
        if !delta_velocity.is_finite() || !velocity.is_finite() {
            return false;
        }
        self.velocity = canonical(velocity);
        true
    }
    /// Set both position and target to `position`, with zero velocity.
    pub fn snap(&mut self, position: f32) -> bool {
        if !position.is_finite() {
            return false;
        }
        self.position = canonical(position);
        self.target = self.position;
        self.velocity = 0.;
        true
    }
    /// Advance using fixed-tick dt; variable frame dt breaks replay determinism.
    pub fn step(&mut self, dt: f32) -> f32 {
        if let Some(next) = self.advanced(dt) {
            *self = next;
        }
        self.position
    }
    pub(crate) fn advanced(self, dt: f32) -> Option<Self> {
        if !dt.is_finite() || dt <= 0. {
            return None;
        }
        let h = f64::from(dt) / 4.;
        let omega = f64::from(self.config.angular_frequency);
        let k = omega * omega;
        let c = (2. * f64::from(self.config.damping_ratio)) * omega;
        let denominator = (1. + h * c) + (h * h) * k;
        let target = f64::from(self.target);
        let mut y = f64::from(self.position) - target;
        let mut velocity = f64::from(self.velocity);
        for _ in 0..4 {
            velocity = (velocity - (h * k) * y) / denominator;
            y += h * velocity;
            if !y.is_finite() || !velocity.is_finite() {
                return None;
            }
        }
        let position = (target + y) as f32;
        let velocity = velocity as f32;
        if !position.is_finite() || !velocity.is_finite() {
            return None;
        }
        Some(Self {
            position: canonical(position),
            velocity: canonical(velocity),
            ..self
        })
    }
    /// Return `true` if settled.
    pub fn is_settled(&self, pos_eps: f32, vel_eps: f32) -> bool {
        pos_eps.is_finite()
            && vel_eps.is_finite()
            && pos_eps >= 0.
            && vel_eps >= 0.
            && (f64::from(self.position) - f64::from(self.target)).abs() <= f64::from(pos_eps)
            && self.velocity.abs() <= vel_eps
    }
}
