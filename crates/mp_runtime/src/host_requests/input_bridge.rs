//! Bounded opt-in clipboard read and single-line IME queues (0 alloc when idle).

use super::Queue;
use crate::GameApp;

/// Maximum clipboard requests constant.
pub const MAX_CLIPBOARD_REQUESTS: usize = 4;
/// Maximum clipboard replies constant.
pub const MAX_CLIPBOARD_REPLIES: usize = 4;
/// Maximum clipboard bytes constant.
pub const MAX_CLIPBOARD_BYTES: usize = 4_096;
/// Maximum ime requests constant.
pub const MAX_IME_REQUESTS: usize = 4;
/// Maximum ime events constant.
pub const MAX_IME_EVENTS: usize = 8;
/// Maximum ime text bytes constant.
pub const MAX_IME_TEXT_BYTES: usize = 256;

fn truncate_utf8(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    input[..end].to_owned()
}

/// Reply returned by the host for an opt-in clipboard read request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardReply {
    /// Whether success flag is enabled.
    pub ok: bool,
    /// Text.
    pub text: Option<String>,
    /// Error.
    pub error: Option<String>,
}

impl ClipboardReply {
    /// Decode a UTF-8 JSON wire reply, capping text to [`MAX_CLIPBOARD_BYTES`].
    pub fn from_wire_json(payload: &[u8]) -> Self {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(payload) else {
            return Self {
                ok: false,
                text: None,
                error: Some("invalid clipboard reply JSON".into()),
            };
        };
        let text = value["text"]
            .as_str()
            .map(|s| truncate_utf8(s, MAX_CLIPBOARD_BYTES));
        Self {
            ok: value["ok"].as_bool().unwrap_or(false),
            text,
            error: value["error"].as_str().map(str::to_owned),
        }
    }
}

/// Host command to show or dismiss single-line soft-keyboard input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeRequest {
    /// Show variant.
    Show {
        /// Initial.
        initial: String,
        /// Hint.
        hint: String,
        /// Maximum length.
        max_len: u32,
    },
    /// Hide variant.
    Hide,
}

/// Kind of event emitted by the platform single-line IME field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeEventKind {
    /// Text variant.
    Text,
    /// Submit variant.
    Submit,
    /// Desktop preview replies to each Show or Hide with Cancel and the
    /// sentinel text `ime_unavailable` when no soft keyboard is available.
    Cancel,
}

/// Event delivered from the platform single-line IME field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImeEvent {
    /// Kind.
    pub kind: ImeEventKind,
    /// Text.
    pub text: String,
}

impl ImeEvent {
    /// Decode a UTF-8 JSON wire event, capping text to [`MAX_IME_TEXT_BYTES`].
    pub fn from_wire_json(payload: &[u8]) -> Option<Self> {
        let value = serde_json::from_slice::<serde_json::Value>(payload).ok()?;
        let kind = match value["kind"].as_str()? {
            "text" => ImeEventKind::Text,
            "submit" => ImeEventKind::Submit,
            "cancel" => ImeEventKind::Cancel,
            _ => return None,
        };
        let raw = value["text"].as_str().unwrap_or_default();
        Some(Self {
            kind,
            text: truncate_utf8(raw, MAX_IME_TEXT_BYTES),
        })
    }
}

pub(crate) struct InputBridgeQueues {
    clipboard_requests: u8,
    clipboard_replies: Queue<ClipboardReply, MAX_CLIPBOARD_REPLIES>,
    ime_requests: Queue<ImeRequest, MAX_IME_REQUESTS>,
    ime_events: Queue<ImeEvent, MAX_IME_EVENTS>,
}

impl InputBridgeQueues {
    pub(crate) fn new() -> Self {
        Self {
            clipboard_requests: 0,
            clipboard_replies: Queue::new(),
            ime_requests: Queue::new(),
            ime_events: Queue::new(),
        }
    }
}

impl GameApp {
    /// Request an opt-in clipboard read from the host (bounded queue).
    pub fn request_clipboard_read(&mut self) -> bool {
        let q = &mut self.host_requests.input_bridge;
        if usize::from(q.clipboard_requests) >= MAX_CLIPBOARD_REQUESTS {
            return false;
        }
        q.clipboard_requests += 1;
        true
    }

    /// Consume one pending clipboard read request on the host side.
    pub fn take_clipboard_request(&mut self) -> bool {
        let q = &mut self.host_requests.input_bridge;
        if q.clipboard_requests == 0 {
            return false;
        }
        q.clipboard_requests -= 1;
        true
    }

    /// Push a host clipboard reply into the bounded reply queue.
    pub fn apply_clipboard_reply(&mut self, reply: ClipboardReply) {
        self.host_requests
            .input_bridge
            .clipboard_replies
            .push(reply);
    }

    /// Drain clipboard replies in delivery order.
    pub fn clipboard_replies(&mut self) -> impl Iterator<Item = ClipboardReply> + '_ {
        std::iter::from_fn(|| self.host_requests.input_bridge.clipboard_replies.pop())
    }

    /// Ask the host to show single-line soft-keyboard input.
    pub fn request_ime_show(
        &mut self,
        initial: impl Into<String>,
        hint: impl Into<String>,
        max_len: u32,
    ) -> bool {
        let initial = truncate_utf8(&initial.into(), MAX_IME_TEXT_BYTES);
        let hint = truncate_utf8(&hint.into(), MAX_IME_TEXT_BYTES);
        self.host_requests
            .input_bridge
            .ime_requests
            .push(ImeRequest::Show {
                initial,
                hint,
                max_len: max_len.min(MAX_IME_TEXT_BYTES as u32),
            })
    }

    /// Ask the host to dismiss the single-line soft-keyboard input.
    pub fn request_ime_hide(&mut self) -> bool {
        self.host_requests
            .input_bridge
            .ime_requests
            .push(ImeRequest::Hide)
    }

    /// Consume the next pending IME command on the host side.
    pub fn take_ime_request(&mut self) -> Option<ImeRequest> {
        self.host_requests.input_bridge.ime_requests.pop()
    }

    /// Hosts can defer consuming an IME request until its reply will fit.
    pub fn ime_event_slots_remaining(&self) -> usize {
        MAX_IME_EVENTS - self.host_requests.input_bridge.ime_events.len
    }

    /// Push a platform IME event into the bounded event queue.
    pub fn push_ime_event(&mut self, event: ImeEvent) {
        self.host_requests.input_bridge.ime_events.push(event);
    }

    /// Drain IME events in delivery order.
    pub fn ime_events(&mut self) -> impl Iterator<Item = ImeEvent> + '_ {
        std::iter::from_fn(|| self.host_requests.input_bridge.ime_events.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_and_ime_queues_are_bounded_and_decode_safely() {
        let scene = mp_schema::Scene {
            version: 1,
            name: "ime".into(),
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
        for _ in 0..MAX_CLIPBOARD_REQUESTS {
            assert!(app.request_clipboard_read());
        }
        assert!(!app.request_clipboard_read());
        for _ in 0..MAX_CLIPBOARD_REQUESTS {
            assert!(app.take_clipboard_request());
        }
        assert!(!app.take_clipboard_request());

        let long_text = "x".repeat(MAX_CLIPBOARD_BYTES + 128);
        let payload = serde_json::json!({ "ok": true, "text": long_text }).to_string();
        let reply = ClipboardReply::from_wire_json(payload.as_bytes());
        assert!(reply.ok);
        assert_eq!(reply.text.as_deref().unwrap().len(), MAX_CLIPBOARD_BYTES);

        assert!(app.request_ime_show("hi", "name", 999));
        let Some(ImeRequest::Show { max_len, .. }) = app.take_ime_request() else {
            panic!("expected Show");
        };
        assert_eq!(max_len, MAX_IME_TEXT_BYTES as u32);
        let ev = ImeEvent::from_wire_json(br#"{"kind":"submit","text":"Alice"}"#).unwrap();
        assert_eq!(ev.kind, ImeEventKind::Submit);
        assert_eq!(ev.text, "Alice");
        assert!(ImeEvent::from_wire_json(br#"{"kind":"bogus","text":"x"}"#).is_none());
    }
}
