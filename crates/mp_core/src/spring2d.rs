//! Two independent axes with atomic validation and rollback.
//! Use fixed-tick dt for replay determinism, never variable frame dt.
use crate::spring::{Spring1d, SpringConfig, SpringError};

#[derive(Clone, Copy, Debug, PartialEq)]
/// Spring2d.
pub struct Spring2d {
    axes: [Spring1d; 2],
}
impl Spring2d {
    /// Create a new instance.
    pub fn new(position: [f32; 2], config: SpringConfig) -> Result<Self, SpringError> {
        config.validate()?;
        Ok(Self {
            axes: [
                Spring1d::new(position[0], config)?,
                Spring1d::new(position[1], config)?,
            ],
        })
    }
    /// Creates a 2D spring with [`SpringConfig::snappy`], clamping non-finite coords to `0.0`.
    pub fn snappy(initial: [f32; 2]) -> Self {
        Self::from_validated_preset(initial, SpringConfig::snappy())
    }
    /// Creates a 2D spring with [`SpringConfig::bouncy`], clamping non-finite coords to `0.0`.
    pub fn bouncy(initial: [f32; 2]) -> Self {
        Self::from_validated_preset(initial, SpringConfig::bouncy())
    }
    /// Creates a 2D spring with [`SpringConfig::critically_damped`], clamping non-finite coords to `0.0`.
    pub fn critically_damped(initial: [f32; 2]) -> Self {
        Self::from_validated_preset(initial, SpringConfig::critically_damped())
    }
    fn from_validated_preset(initial: [f32; 2], config: SpringConfig) -> Self {
        let safe = [
            if initial[0].is_finite() {
                initial[0]
            } else {
                0.0
            },
            if initial[1].is_finite() {
                initial[1]
            } else {
                0.0
            },
        ];
        Self::new(safe, config).expect("built-in spring preset is valid")
    }
    /// Position.
    pub fn position(&self) -> [f32; 2] {
        self.axes.map(|a| a.position())
    }
    /// Velocity.
    pub fn velocity(&self) -> [f32; 2] {
        self.axes.map(|a| a.velocity())
    }
    /// Target.
    pub fn target(&self) -> [f32; 2] {
        self.axes.map(|a| a.target())
    }
    fn change(&mut self, value: [f32; 2], action: fn(&mut Spring1d, f32) -> bool) -> bool {
        let mut next = *self;
        if !action(&mut next.axes[0], value[0]) || !action(&mut next.axes[1], value[1]) {
            return false;
        }
        *self = next;
        true
    }
    /// Set target.
    pub fn set_target(&mut self, target: [f32; 2]) -> bool {
        self.change(target, Spring1d::set_target)
    }
    /// Impulse.
    pub fn impulse(&mut self, velocity: [f32; 2]) -> bool {
        self.change(velocity, Spring1d::impulse)
    }
    /// Set both position and target to `position`, with zero velocity on both axes.
    pub fn snap(&mut self, position: [f32; 2]) -> bool {
        self.change(position, Spring1d::snap)
    }
    /// Step.
    pub fn step(&mut self, dt: f32) -> [f32; 2] {
        if let (Some(x), Some(y)) = (self.axes[0].advanced(dt), self.axes[1].advanced(dt)) {
            self.axes = [x, y];
        }
        self.position()
    }
    /// Return `true` if settled.
    pub fn is_settled(&self, pos_eps: f32, vel_eps: f32) -> bool {
        self.axes.iter().all(|a| a.is_settled(pos_eps, vel_eps))
    }
}
