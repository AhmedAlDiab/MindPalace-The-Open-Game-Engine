//! Bounded Billing and Play Games request/reply queues (zero heap allocations when idle).

use mp_platform::{
    AuthReply, BillingProductType, BillingReply, GpgsOpReply, SnapshotConflictPolicy,
};

use super::Queue;
use crate::GameApp;

/// Outbound Billing command queued by game systems for the platform host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BillingRequest {
    QueryProducts {
        product_type: BillingProductType,
        product_ids: Vec<String>,
    },
    Purchase {
        product_type: BillingProductType,
        product_id: String,
    },
    Restore,
    Acknowledge {
        token: String,
    },
    Consume {
        token: String,
    },
}

/// Outbound Play Games command queued by game systems for the platform host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GamesRequest {
    SignIn,
    UnlockAchievement {
        id: String,
    },
    IncrementAchievement {
        id: String,
        steps: u32,
    },
    ShowAchievements,
    SubmitScore {
        leaderboard_id: String,
        score: i64,
    },
    ShowLeaderboard {
        leaderboard_id: Option<String>,
    },
    SubmitEvent {
        event_id: String,
        amount: u64,
    },
    SnapshotOpen {
        name: String,
        create: bool,
    },
    SnapshotRead {
        name: String,
    },
    SnapshotCommit {
        name: String,
        value: Vec<u8>,
        policy: SnapshotConflictPolicy,
    },
}

pub const MAX_GAMES_REQUESTS: usize = 64;

pub(crate) struct ServiceQueues {
    billing_requests: Queue<BillingRequest, 16>,
    billing_replies: Queue<BillingReply, 16>,
    games_requests: Queue<GamesRequest, MAX_GAMES_REQUESTS>,
    auth_replies: Queue<AuthReply, 8>,
    gpgs_op_replies: Queue<GpgsOpReply, 16>,
}

impl ServiceQueues {
    pub(crate) fn new() -> Self {
        Self {
            billing_requests: Queue::new(),
            billing_replies: Queue::new(),
            games_requests: Queue::new(),
            auth_replies: Queue::new(),
            gpgs_op_replies: Queue::new(),
        }
    }
}

impl GameApp {
    /// Queue a Billing request for the host to dispatch outside `step()`.
    pub fn request_billing(&mut self, request: BillingRequest) -> bool {
        self.host_requests.services.billing_requests.push(request)
    }

    /// Drain pending Billing requests on the platform host.
    pub fn drain_billing_requests(&mut self) -> impl Iterator<Item = BillingRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.services.billing_requests.pop())
    }

    /// Deliver one decoded Billing reply from the host to the game.
    pub fn push_billing_reply(&mut self, reply: BillingReply) -> bool {
        self.host_requests.services.billing_replies.push(reply)
    }

    /// Consume the next Billing reply, if any.
    pub fn take_billing_reply(&mut self) -> Option<BillingReply> {
        self.host_requests.services.billing_replies.pop()
    }

    /// Queue a Play Games request for the host to dispatch outside `step()`.
    pub fn request_games(&mut self, request: GamesRequest) -> bool {
        self.host_requests.services.games_requests.push(request)
    }

    /// Drain pending Play Games requests on the platform host.
    pub fn drain_games_requests(&mut self) -> impl Iterator<Item = GamesRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.services.games_requests.pop())
    }

    /// Number of Play Games requests dropped because the queue was full.
    pub fn dropped_games_request_count(&self) -> u32 {
        self.host_requests.services.games_requests.dropped
    }

    /// Deliver one decoded Play Games auth reply from the host.
    pub fn push_auth_reply(&mut self, reply: AuthReply) -> bool {
        self.host_requests.services.auth_replies.push(reply)
    }

    /// Consume the next Play Games auth reply, if any.
    pub fn take_auth_reply(&mut self) -> Option<AuthReply> {
        self.host_requests.services.auth_replies.pop()
    }

    /// Deliver one decoded Play Games operation reply from the host.
    pub fn push_gpgs_op_reply(&mut self, reply: GpgsOpReply) -> bool {
        self.host_requests.services.gpgs_op_replies.push(reply)
    }

    /// Consume the next Play Games operation reply, if any.
    pub fn take_gpgs_op_reply(&mut self) -> Option<GpgsOpReply> {
        self.host_requests.services.gpgs_op_replies.pop()
    }
}
