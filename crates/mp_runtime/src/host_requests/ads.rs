//! App-owned queues keep JNI and SDK work outside the fixed simulation step.
use crate::GameApp;
use mp_platform::{AdEventKind, AdEventReply, AdKind, ConsentReply};

#[derive(Clone, Debug, PartialEq)]
/// Ad request enumeration.
pub enum AdRequest {
    /// Request consent variant.
    RequestConsent,
    /// Show privacy options variant.
    ShowPrivacyOptions,
    /// Load variant.
    Load {
        /// Kind.
        kind: AdKind,
        /// Placement.
        placement: String,
    },
    /// Show variant.
    Show {
        /// Kind.
        kind: AdKind,
        /// Placement.
        placement: String,
    },
    /// Show native variant.
    ShowNative {
        /// Placement.
        placement: String,
        /// Canvas rectangle.
        canvas_rect: [f32; 4],
        /// Whether dark is enabled.
        dark: bool,
    },
    /// Show native physical variant.
    ShowNativePhysical {
        /// Placement.
        placement: String,
        /// Rectangle in pixels.
        rect_px: [i32; 4],
        /// Whether dark is enabled.
        dark: bool,
    },
    /// Hide banner variant.
    HideBanner,
    /// Destroy banner variant.
    DestroyBanner,
    /// Hide native variant.
    HideNative,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
/// Ad state enumeration.
pub enum AdState {
    #[default]
    /// Idle variant.
    Idle,
    /// Loaded variant.
    Loaded,
    /// Shown variant.
    Shown,
    /// Closed variant.
    Closed,
    /// Hidden variant.
    Hidden,
    /// Failed variant.
    Failed,
}

pub(super) struct AdEvents {
    slots: Box<[Option<AdEventReply>; 64]>,
    len: usize,
    head: usize,
    dropped: u32,
    states: [AdState; AdKind::COUNT],
}
impl AdEvents {
    pub(super) fn new() -> Self {
        Self {
            slots: vec![None; 64].into_boxed_slice().try_into().unwrap(),
            len: 0,
            head: 0,
            dropped: 0,
            states: [AdState::Idle; 7],
        }
    }
    fn remove(&mut self, index: usize) -> Option<AdEventReply> {
        let event = self.slots[(self.head + index) % 64].take();
        if index == 0 {
            self.head = (self.head + 1) % 64;
        } else {
            for i in index..self.len - 1 {
                self.slots[(self.head + i) % 64] = self.slots[(self.head + i + 1) % 64].take();
            }
        }
        self.len -= 1;
        event
    }
    fn push(&mut self, event: AdEventReply) -> bool {
        use AdEventKind::*;
        let state = &mut self.states[event.kind.index()];
        *state = match event.event {
            Loaded => AdState::Loaded,
            Shown => AdState::Shown,
            Closed => AdState::Closed,
            Hidden | Destroyed => AdState::Hidden,
            Failed => AdState::Failed,
            _ => *state,
        };
        let mut preserved = true;
        if self.len == 64 {
            let index = (0..self.len).find(|&i| {
                self.slots[(self.head + i) % 64].as_ref().is_some_and(|e| {
                    matches!(
                        e.event,
                        Shown | Clicked | Impression | Initialized | Unknown
                    )
                })
            });
            self.dropped = self.dropped.saturating_add(1);
            if let Some(index) = index {
                self.remove(index);
            } else {
                // Never sacrifice a terminal event for a new observational event.
                if matches!(
                    event.event,
                    Shown | Clicked | Impression | Initialized | Unknown
                ) {
                    return false;
                }
                log::warn!(
                    "ad reply queue full of terminal events; evicting oldest (dropped={})",
                    self.dropped
                );
                self.remove(0);
                preserved = false;
            }
        }
        self.slots[(self.head + self.len) % 64] = Some(event);
        self.len += 1;
        preserved
    }
}

impl GameApp {
    /// Queue host work. Returns false when the 16-request queue is full.
    pub fn request_ad(&mut self, request: AdRequest) -> bool {
        self.host_requests.ads.push(request)
    }
    /// Drain ad requests.
    pub fn drain_ad_requests(&mut self) -> impl Iterator<Item = AdRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.ads.pop())
    }
    /// Update state and enqueue; false means a terminal event was lost or the incoming event rejected.
    pub fn push_ad_event(&mut self, event: AdEventReply) -> bool {
        self.host_requests.ad_events.push(event)
    }
    /// Destructive FIFO single-consumer drain: drain in exactly one ad system.
    pub fn take_ad_event(&mut self) -> Option<AdEventReply> {
        let events = &mut self.host_requests.ad_events;
        if events.len == 0 {
            None
        } else {
            events.remove(0)
        }
    }
    /// Dropped ad events.
    pub fn dropped_ad_events(&self) -> u32 {
        self.host_requests.ad_events.dropped
    }
    /// Last-known lifecycle state; does not consume events.
    pub fn ad_state(&self, kind: AdKind) -> AdState {
        self.host_requests.ad_events.states[kind.index()]
    }
    /// Push consent event.
    pub fn push_consent_event(&mut self, event: ConsentReply) -> bool {
        self.host_requests.consent_state = Some(event.clone());
        self.host_requests.consent_events.push(event)
    }
    /// Destructive FIFO single-consumer drain: drain in exactly one ad system.
    pub fn take_consent_event(&mut self) -> Option<ConsentReply> {
        self.host_requests.consent_events.pop()
    }
    /// Consent state.
    pub fn consent_state(&self) -> Option<&ConsentReply> {
        self.host_requests.consent_state.as_ref()
    }
    /// Push host resumed.
    pub fn push_host_resumed(&mut self) {
        self.host_requests.resumed = true;
    }
    /// Consume a latched foreground transition, including resumes during pause.
    pub fn take_host_resumed(&mut self) -> bool {
        std::mem::take(&mut self.host_requests.resumed)
    }
    /// Physical surface dimensions, supplied by the host; outside state_hash.
    pub fn surface_size(&self) -> Option<[u32; 2]> {
        self.surface_size
    }
    /// Retain the last valid surface through teardown and rotation gaps.
    pub fn set_surface_size(&mut self, size: Option<[u32; 2]>) {
        if let Some([w, h]) = size
            && w > 0
            && h > 0
        {
            self.surface_size = size;
        }
    }
}
