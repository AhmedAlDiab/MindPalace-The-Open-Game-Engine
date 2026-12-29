//! Self-clearing transient overlay text / banner state for HUD status alerts.

/// Maximum UTF-8 byte length stored in the inline overlay banner buffer.
pub const MAX_OVERLAY_BYTES: usize = 128;

/// Zero-allocation transient overlay text with optional tick-down expiry.
#[derive(Clone)]
pub struct OverlayState {
    buf: [u8; MAX_OVERLAY_BYTES],
    len: usize,
    ttl_ticks: Option<u32>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for OverlayState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OverlayState")
            .field("text", &self.text())
            .field("ttl_ticks", &self.ttl_ticks)
            .finish()
    }
}

impl OverlayState {
    /// Create an empty overlay state.
    pub const fn new() -> Self {
        Self {
            buf: [0; MAX_OVERLAY_BYTES],
            len: 0,
            ttl_ticks: None,
        }
    }

    /// Set persistent overlay text, or clear it with `None` / empty string.
    pub fn set_text(&mut self, text: Option<&str>) {
        match text {
            Some(s) if !s.is_empty() => {
                self.write(s);
                self.ttl_ticks = None;
            }
            _ => self.clear(),
        }
    }

    /// Show transient banner text that clears automatically after `ttl_ticks` ticks.
    pub fn show_banner(&mut self, text: &str, ttl_ticks: u32) {
        if text.is_empty() || ttl_ticks == 0 {
            self.clear();
            return;
        }
        self.write(text);
        self.ttl_ticks = Some(ttl_ticks);
    }

    /// Clear any active overlay text immediately.
    pub fn clear(&mut self) {
        self.len = 0;
        self.ttl_ticks = None;
    }

    /// Advance the expiry counter by one fixed tick.
    pub fn tick(&mut self) {
        if let Some(ttl) = self.ttl_ticks.as_mut() {
            if *ttl <= 1 {
                self.clear();
            } else {
                *ttl -= 1;
            }
        }
    }

    /// Return the currently visible overlay text, if any.
    pub fn text(&self) -> Option<&str> {
        if self.len == 0 {
            None
        } else {
            core::str::from_utf8(&self.buf[..self.len]).ok()
        }
    }

    fn write(&mut self, s: &str) {
        let mut end = s.len().min(MAX_OVERLAY_BYTES);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        let raw = &s.as_bytes()[..end];
        self.buf[..raw.len()].copy_from_slice(raw);
        self.len = raw.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_expires_after_ttl_ticks() {
        let mut o = OverlayState::new();
        assert_eq!(o.text(), None);
        o.show_banner("LEVEL UP", 2);
        assert_eq!(o.text(), Some("LEVEL UP"));
        o.tick();
        assert_eq!(o.text(), Some("LEVEL UP"));
        o.tick();
        assert_eq!(o.text(), None);
    }

    #[test]
    fn persistent_text_does_not_expire_and_clears() {
        let mut o = OverlayState::new();
        o.set_text(Some("PAUSED"));
        o.tick();
        o.tick();
        assert_eq!(o.text(), Some("PAUSED"));
        o.set_text(None);
        assert_eq!(o.text(), None);
    }
}
