//! Zero-allocation ad pacing state machine for mobile games.
//!
//! Enforces interstitial cadence, post-rewarded cooldown, delayed banner
//! entry, tutorial deferral, exponential retry backoff, stale banner-reload
//! reservation timeout, and `AdEventKind::Unknown` diagnostics.

use mp_platform::{AdEventKind, AdEventReply, AdKind};
use mp_runtime::{AdRequest, GameApp};

/// Tunable cadence and backoff timers (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdPacingConfig {
    /// Minimum completed rounds between interstitials (typically 3..=5).
    pub interstitial_cadence: u32,
    /// Minimum seconds after a rewarded ad before an interstitial may show.
    pub post_rewarded_cooldown_secs: f32,
    /// Seconds of active play before requesting the first banner.
    pub banner_delay_secs: f32,
    /// Defer banners until the tutorial finishes.
    pub defer_banner_during_tutorial: bool,
    /// Initial retry delay after a load/show failure.
    pub retry_base_secs: f32,
    /// Maximum retry delay after repeated failures.
    pub retry_max_secs: f32,
    /// Timeout before a pending banner reservation is released as stale.
    pub banner_reservation_timeout_secs: f32,
}

impl Default for AdPacingConfig {
    fn default() -> Self {
        Self {
            interstitial_cadence: 3,
            post_rewarded_cooldown_secs: 45.0,
            banner_delay_secs: 60.0,
            defer_banner_during_tutorial: true,
            retry_base_secs: 4.0,
            retry_max_secs: 120.0,
            banner_reservation_timeout_secs: 20.0,
        }
    }
}

impl AdPacingConfig {
    /// Return a copy with non-finite or out-of-range durations replaced by safe finite defaults.
    pub fn sanitized(self) -> Self {
        let defaults = Self::default();
        let nonneg = |v: f32, d: f32| if v.is_finite() && v >= 0.0 { v } else { d };
        let at_least = |v: f32, min: f32, d: f32| {
            if v.is_finite() {
                v.max(min)
            } else {
                d.max(min)
            }
        };
        let retry_base_secs = at_least(self.retry_base_secs, 1.0, defaults.retry_base_secs);
        let retry_max_secs = at_least(
            self.retry_max_secs,
            retry_base_secs,
            defaults.retry_max_secs.max(retry_base_secs),
        );
        Self {
            interstitial_cadence: self.interstitial_cadence.max(1),
            post_rewarded_cooldown_secs: nonneg(
                self.post_rewarded_cooldown_secs,
                defaults.post_rewarded_cooldown_secs,
            ),
            banner_delay_secs: nonneg(self.banner_delay_secs, defaults.banner_delay_secs),
            defer_banner_during_tutorial: self.defer_banner_during_tutorial,
            retry_base_secs,
            retry_max_secs,
            banner_reservation_timeout_secs: at_least(
                self.banner_reservation_timeout_secs,
                1.0,
                defaults.banner_reservation_timeout_secs,
            ),
        }
    }
}

/// Zero-allocation pacing verdict returned by [`AdPacingPolicy::tick`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdPacingDecision {
    /// Whether show interstitial is enabled.
    pub show_interstitial: bool,
    /// Whether request banner is enabled.
    pub request_banner: bool,
    /// Whether release stale banner is enabled.
    pub release_stale_banner: bool,
}

/// Reusable zero-allocation ad pacing state machine.
#[derive(Clone, Copy, Debug)]
pub struct AdPacingPolicy {
    config: AdPacingConfig,
    session_secs: f32,
    tutorial_active: bool,
    rounds_since_interstitial: u32,
    rewarded_cooldown_remaining: f32,
    retry_remaining: [f32; AdKind::COUNT],
    retry_failures: [u32; AdKind::COUNT],
    banner_requested: bool,
    banner_visible: bool,
    banner_pending_secs: f32,
    unknown_events: u32,
}

impl AdPacingPolicy {
    /// Create a new instance.
    pub fn new(config: AdPacingConfig) -> Self {
        Self {
            config: config.sanitized(),
            session_secs: 0.0,
            tutorial_active: false,
            rounds_since_interstitial: 0,
            rewarded_cooldown_remaining: 0.0,
            retry_remaining: [0.0; AdKind::COUNT],
            retry_failures: [0; AdKind::COUNT],
            banner_requested: false,
            banner_visible: false,
            banner_pending_secs: 0.0,
            unknown_events: 0,
        }
    }

    /// Set tutorial active.
    pub fn set_tutorial_active(&mut self, active: bool) {
        self.tutorial_active = active;
    }

    /// Record round end.
    pub fn record_round_end(&mut self) {
        self.rounds_since_interstitial = self.rounds_since_interstitial.saturating_add(1);
    }

    /// Unknown event count.
    pub fn unknown_event_count(&self) -> u32 {
        self.unknown_events
    }

    /// Banner pending.
    pub fn banner_pending(&self) -> bool {
        self.banner_requested && !self.banner_visible
    }

    /// Can show interstitial.
    pub fn can_show_interstitial(&self) -> bool {
        let cadence = self.config.interstitial_cadence.max(1);
        !self.tutorial_active
            && self.rounds_since_interstitial >= cadence
            && self.rewarded_cooldown_remaining <= 0.0
            && self.retry_remaining[AdKind::Interstitial.index()] <= 0.0
    }

    /// Should request banner.
    pub fn should_request_banner(&self) -> bool {
        let tut_ok = !self.config.defer_banner_during_tutorial || !self.tutorial_active;
        tut_ok
            && !self.banner_requested
            && !self.banner_visible
            && self.session_secs >= self.config.banner_delay_secs.max(0.0)
            && self.retry_remaining[AdKind::Banner.index()] <= 0.0
    }

    /// Advance internal timers by `dt_secs` (negative/non-finite inputs ignored).
    pub fn tick(&mut self, dt_secs: f32) -> AdPacingDecision {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return AdPacingDecision::default();
        }
        self.session_secs = (self.session_secs + dt_secs).min(f32::MAX);
        self.rewarded_cooldown_remaining = (self.rewarded_cooldown_remaining - dt_secs).max(0.0);
        for rem in &mut self.retry_remaining {
            *rem = (*rem - dt_secs).max(0.0);
        }
        let mut release_stale_banner = false;
        if self.banner_pending() {
            self.banner_pending_secs = (self.banner_pending_secs + dt_secs).min(f32::MAX);
            if self.banner_pending_secs >= self.config.banner_reservation_timeout_secs.max(1.0) {
                self.banner_requested = false;
                self.banner_pending_secs = 0.0;
                release_stale_banner = true;
            }
        }
        AdPacingDecision {
            show_interstitial: self.can_show_interstitial(),
            request_banner: self.should_request_banner(),
            release_stale_banner,
        }
    }

    /// Update state from a decoded [`AdEventReply`].
    pub fn on_ad_event(&mut self, reply: &AdEventReply) {
        let idx = reply.kind.index();
        match reply.event {
            AdEventKind::Rewarded => {
                self.rewarded_cooldown_remaining = self.config.post_rewarded_cooldown_secs.max(0.0);
                self.retry_failures[idx] = 0;
                self.retry_remaining[idx] = 0.0;
            }
            AdEventKind::Loaded => {
                self.retry_failures[idx] = 0;
                self.retry_remaining[idx] = 0.0;
                if reply.kind == AdKind::Banner {
                    self.banner_visible = true;
                    self.banner_requested = false;
                    self.banner_pending_secs = 0.0;
                }
            }
            AdEventKind::Shown if reply.kind == AdKind::Interstitial => {
                self.rounds_since_interstitial = 0;
            }
            AdEventKind::Hidden | AdEventKind::Destroyed if reply.kind == AdKind::Banner => {
                self.banner_visible = false;
                self.banner_requested = false;
                self.banner_pending_secs = 0.0;
            }
            AdEventKind::Failed => {
                let fail = self.retry_failures[idx].saturating_add(1);
                self.retry_failures[idx] = fail;
                let shift = (fail - 1).min(8);
                let base = f64::from(self.config.retry_base_secs.max(1.0));
                let max = f64::from(self.config.retry_max_secs).max(base);
                self.retry_remaining[idx] = (base * f64::from(1u32 << shift)).min(max) as f32;
                if reply.kind == AdKind::Banner {
                    self.banner_requested = false;
                    self.banner_pending_secs = 0.0;
                }
            }
            AdEventKind::Unknown => {
                self.unknown_events = self.unknown_events.saturating_add(1);
            }
            _ => {}
        }
    }

    /// Enqueue permitted banner/interstitial requests onto `app` without allocating when idle.
    pub fn apply_to_app(
        &mut self,
        app: &mut GameApp,
        interstitial_placement: &str,
        banner_placement: &str,
    ) -> AdPacingDecision {
        let decision = AdPacingDecision {
            show_interstitial: self.can_show_interstitial(),
            request_banner: self.should_request_banner(),
            release_stale_banner: false,
        };
        if decision.request_banner
            && app.request_ad(AdRequest::Load {
                kind: AdKind::Banner,
                placement: banner_placement.to_owned(),
            })
        {
            self.banner_requested = true;
            self.banner_pending_secs = 0.0;
        }
        if decision.show_interstitial
            && app.request_ad(AdRequest::Show {
                kind: AdKind::Interstitial,
                placement: interstitial_placement.to_owned(),
            })
        {
            self.rounds_since_interstitial = 0;
        }
        decision
    }
}

#[cfg(test)]
#[path = "ad_pacing_tests.rs"]
mod tests;
