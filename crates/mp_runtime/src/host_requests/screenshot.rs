//! Bounded screenshot request, capture, and reply queues.
//!
//! Idle frames allocate zero heap bytes: requests and replies live in
//! fixed-capacity ring buffers and captures occupy a single `Option` slot.

use super::Queue;
use crate::GameApp;

/// Maximum screenshot requests constant.
pub const MAX_SCREENSHOT_REQUESTS: usize = 4;
/// Maximum screenshot replies constant.
pub const MAX_SCREENSHOT_REPLIES: usize = 4;

/// Host action taken once a screenshot has been captured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenshotAction {
    /// Deliver raw RGBA pixels to `GameApp::take_screenshot` only.
    MemoryOnly,
    /// Save a PNG to device/desktop storage (`MediaStore` / `screenshots/`).
    #[default]
    Save,
    /// Open the platform share sheet with a PNG image (Android `FileProvider`).
    Share,
    /// Save a PNG and open the platform share sheet.
    SaveAndShare,
}

impl ScreenshotAction {
    /// Borrow as string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MemoryOnly => "memory_only",
            Self::Save => "save",
            Self::Share => "share",
            Self::SaveAndShare => "save_and_share",
        }
    }

    /// Wants save.
    pub const fn wants_save(self) -> bool {
        matches!(self, Self::Save | Self::SaveAndShare)
    }

    /// Wants share.
    pub const fn wants_share(self) -> bool {
        matches!(self, Self::Share | Self::SaveAndShare)
    }
}

/// Game-to-host screenshot request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotRequest {
    /// Label.
    pub label: String,
    /// Whether hide ui is enabled.
    pub hide_ui: bool,
    /// Action.
    pub action: ScreenshotAction,
}

impl ScreenshotRequest {
    /// Create a new instance.
    pub fn new(label: impl Into<String>, hide_ui: bool, action: ScreenshotAction) -> Self {
        Self {
            label: label.into(),
            hide_ui,
            action,
        }
    }

    /// Save.
    pub fn save(label: impl Into<String>) -> Self {
        Self::new(label, false, ScreenshotAction::Save)
    }

    /// Share.
    pub fn share(label: impl Into<String>, hide_ui: bool) -> Self {
        Self::new(label, hide_ui, ScreenshotAction::Share)
    }
}

/// Tightly packed RGBA8 pixel capture returned to the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotCapture {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// RGBA.
    pub rgba: Vec<u8>,
    /// Label.
    pub label: String,
}

/// Result reported by the host after handling a save/share request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotReply {
    /// Whether success flag is enabled.
    pub ok: bool,
    /// Label.
    pub label: String,
    /// Path.
    pub path: Option<String>,
    /// Error.
    pub error: Option<String>,
}

impl ScreenshotReply {
    /// Decode a UTF-8 JSON reply emitted by the Android bridge.
    pub fn from_wire_json(payload: &[u8]) -> Self {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(payload) else {
            return Self {
                ok: false,
                label: String::new(),
                path: None,
                error: Some("invalid screenshot reply JSON".to_owned()),
            };
        };
        Self {
            ok: value["ok"].as_bool().unwrap_or(false),
            label: value["label"].as_str().unwrap_or_default().to_owned(),
            path: value["path"].as_str().map(str::to_owned),
            error: value["error"].as_str().map(str::to_owned),
        }
    }
}

pub(crate) struct ScreenshotQueues {
    requests: Queue<ScreenshotRequest, MAX_SCREENSHOT_REQUESTS>,
    replies: Queue<ScreenshotReply, MAX_SCREENSHOT_REPLIES>,
    capture: Option<ScreenshotCapture>,
}

impl ScreenshotQueues {
    pub(crate) fn new() -> Self {
        Self {
            requests: Queue::new(),
            replies: Queue::new(),
            capture: None,
        }
    }
}

impl GameApp {
    /// Request an end-of-frame offscreen screenshot capture from the host.
    pub fn request_screenshot(&mut self, request: ScreenshotRequest) -> bool {
        self.host_requests.screenshots.requests.push(request)
    }

    /// Consume the next pending screenshot request on the host side.
    pub fn take_screenshot_request(&mut self) -> Option<ScreenshotRequest> {
        self.host_requests.screenshots.requests.pop()
    }

    /// Store the latest captured RGBA frame for the game to inspect.
    pub fn push_screenshot_capture(&mut self, capture: ScreenshotCapture) {
        self.host_requests.screenshots.capture = Some(capture);
    }

    /// Take the latest captured RGBA frame, if one is ready.
    pub fn take_screenshot(&mut self) -> Option<ScreenshotCapture> {
        self.host_requests.screenshots.capture.take()
    }

    /// Push a host save/share completion reply into the bounded reply queue.
    pub fn apply_screenshot_reply(&mut self, reply: ScreenshotReply) {
        self.host_requests.screenshots.replies.push(reply);
    }

    /// Drain screenshot completion replies in delivery order.
    pub fn screenshot_replies(&mut self) -> impl Iterator<Item = ScreenshotReply> + '_ {
        std::iter::from_fn(|| self.host_requests.screenshots.replies.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_request_and_reply_queues_are_bounded() {
        let scene = mp_schema::Scene {
            version: 1,
            name: "shot".into(),
            demo_motion: false,
            canvas: mp_schema::Canvas {
                width: 64,
                height: 64,
                background: [0.0; 4],
            },
            root_entities: Vec::new(),
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        };
        let mut app = GameApp::from_scene(scene, 0).unwrap();
        for i in 0..MAX_SCREENSHOT_REQUESTS {
            let mut req = ScreenshotRequest::save(format!("shot_{i}"));
            req.hide_ui = i % 2 == 1;
            assert!(app.request_screenshot(req));
        }
        assert!(!app.request_screenshot(ScreenshotRequest::save("overflow")));
        for i in 0..MAX_SCREENSHOT_REQUESTS {
            let req = app.take_screenshot_request().unwrap();
            assert_eq!(req.label, format!("shot_{i}"));
            assert_eq!(req.hide_ui, i % 2 == 1);
            assert_eq!(req.action, ScreenshotAction::Save);
        }
        assert!(app.take_screenshot_request().is_none());

        app.push_screenshot_capture(ScreenshotCapture {
            width: 1,
            height: 1,
            label: "red".into(),
            rgba: vec![255, 0, 0, 255],
        });
        let cap = app.take_screenshot().unwrap();
        assert_eq!(cap.rgba, vec![255, 0, 0, 255]);
        assert!(app.take_screenshot().is_none());

        for i in 0..=MAX_SCREENSHOT_REPLIES {
            app.apply_screenshot_reply(ScreenshotReply {
                ok: true,
                label: format!("r_{i}"),
                path: None,
                error: None,
            });
        }
        let replies: Vec<_> = app.screenshot_replies().collect();
        assert_eq!(replies.len(), MAX_SCREENSHOT_REPLIES);
    }

    #[test]
    fn screenshot_reply_parses_json_payload() {
        let ok = ScreenshotReply::from_wire_json(
            br#"{"ok":true,"label":"boss","path":"content://media/1"}"#,
        );
        assert!(ok.ok);
        assert_eq!(ok.label, "boss");
        assert_eq!(ok.path.as_deref(), Some("content://media/1"));
        assert!(ok.error.is_none());

        let bad = ScreenshotReply::from_wire_json(b"not-json");
        assert!(!bad.ok);
        assert_eq!(bad.error.as_deref(), Some("invalid screenshot reply JSON"));
    }
}
