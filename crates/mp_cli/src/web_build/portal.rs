//! Web portal SDK packaging adapters for `mp build web --portal`.

use clap::ValueEnum;

use super::error::{ErrorClass, Failure};

/// Official Poki v2 SDK script URL.
pub(crate) const POKI_SDK_URL: &str = "https://game-cdn.poki.com/scripts/v2/poki-sdk.js";
/// Official CrazyGames v3 SDK script URL.
pub(crate) const CRAZYGAMES_SDK_URL: &str = "https://sdk.crazygames.com/crazygames-sdk-v3.js";
/// Official YouTube Playables SDK script URL.
pub(crate) const YOUTUBE_SDK_URL: &str = "https://www.youtube.com/game_api/v1";

/// Supported web portal packaging targets for `mp build web`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum PortalTarget {
    /// No portal wrapper; preserves zero-external-URL output verbatim.
    #[default]
    None,
    /// itch.io sandboxed iframe packaging (`0` external URLs, offline-safe bridge).
    Itch,
    /// Poki SDK packaging with offline-safe no-op fallback.
    Poki,
    /// CrazyGames SDK v3 packaging with offline-safe no-op fallback.
    #[value(name = "crazygames")]
    CrazyGames,
    /// YouTube Playables SDK packaging with offline-safe no-op fallback (15 MiB ceiling).
    #[value(name = "youtube")]
    YouTube,
}

/// Maximum file count allowed in any portal submission bundle.
pub(crate) const MAX_PORTAL_FILES: usize = 1_500;
/// Maximum initial bundle size in bytes for CrazyGames submissions (20 MB).
pub(crate) const MAX_CRAZYGAMES_BYTES: u64 = 20_000_000;
/// Maximum initial bundle size in bytes for Poki submissions (20 MB).
pub(crate) const MAX_POKI_BYTES: u64 = 20_000_000;
/// Maximum initial bundle size in bytes for itch.io submissions (500 MB).
pub(crate) const MAX_ITCH_BYTES: u64 = 500_000_000;
/// Maximum initial bundle size in bytes for YouTube Playables submissions (15 MiB).
pub(crate) const MAX_YOUTUBE_BYTES: u64 = 15 * 1024 * 1024;

impl PortalTarget {
    /// Fail-closed preflight check for portal file-count and bundle-size limits.
    pub(crate) fn verify_submission_limits(
        self,
        file_count: usize,
        total_bytes: u64,
    ) -> Result<(), Failure> {
        if self == Self::None {
            return Ok(());
        }
        if file_count > MAX_PORTAL_FILES {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "bundle for --portal {} exceeds file limit: {file_count} files > {MAX_PORTAL_FILES}",
                    self.as_str()
                ),
            ));
        }
        let max_bytes = match self {
            Self::None => return Ok(()),
            Self::Itch => MAX_ITCH_BYTES,
            Self::Poki => MAX_POKI_BYTES,
            Self::CrazyGames => MAX_CRAZYGAMES_BYTES,
            Self::YouTube => MAX_YOUTUBE_BYTES,
        };
        if total_bytes > max_bytes {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "bundle for --portal {} exceeds size limit: {total_bytes} B > {max_bytes} B",
                    self.as_str()
                ),
            ));
        }
        Ok(())
    }

    /// Canonical lowercase CLI/JSON identifier.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Itch => "itch",
            Self::Poki => "poki",
            Self::CrazyGames => "crazygames",
            Self::YouTube => "youtube",
        }
    }

    /// Returns `true` if this target references an external portal SDK script.
    pub(crate) fn requires_external_sdk(self) -> bool {
        matches!(self, Self::Poki | Self::CrazyGames | Self::YouTube)
    }

    /// Declared external SDK `<script>` URLs for this target (empty for `none`/`itch`).
    pub(crate) fn external_sdk_scripts(self) -> &'static [&'static str] {
        match self {
            Self::None | Self::Itch => &[],
            Self::Poki => &[POKI_SDK_URL],
            Self::CrazyGames => &[CRAZYGAMES_SDK_URL],
            Self::YouTube => &[YOUTUBE_SDK_URL],
        }
    }

    /// Validate flag combinations involving `--portal` and `--playable`.
    pub(crate) fn validate(self, playable: bool) -> Result<(), Failure> {
        if playable && self.requires_external_sdk() {
            return Err(Failure::new(
                ErrorClass::Usage,
                format!(
                    "--playable cannot be combined with --portal {}: playable ads must stay offline with 0 external URLs",
                    self.as_str()
                ),
            ));
        }
        Ok(())
    }

    /// Deterministic `window.MPPortal` adapter script (`None` for `PortalTarget::None`).
    pub(crate) fn bridge_js(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Itch => Some(ITCH_BRIDGE_JS),
            Self::Poki => Some(POKI_BRIDGE_JS),
            Self::CrazyGames => Some(CRAZYGAMES_BRIDGE_JS),
            Self::YouTube => Some(YOUTUBE_BRIDGE_JS),
        }
    }

    /// HTML `<script>` tags to insert before the module boot script.
    pub(crate) fn html_script_tags(self) -> String {
        let mut out = String::new();
        for url in self.external_sdk_scripts() {
            out.push_str(&format!("  <script src=\"{url}\"></script>\n"));
        }
        if self.bridge_js().is_some() {
            out.push_str("  <script src=\"./portal.js\"></script>\n");
        }
        out
    }

    /// Verify that generated HTML/JS only contains allowlisted external URLs for `self`.
    pub(crate) fn verify_external_urls(self, content: &str) -> Result<(), Failure> {
        let allow = self.external_sdk_scripts();
        let cleaned = super::url_scan::strip_html_comments_and_script_comments(content);
        let mut rest = cleaned.as_str();
        while let Some(idx) = rest.find("http://").or_else(|| rest.find("https://")) {
            let candidate = &rest[idx..];
            let end = candidate
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')'))
                .unwrap_or(candidate.len());
            let url = &candidate[..end];
            if !allow.contains(&url) {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!(
                        "bundle for --portal {} contains disallowed external URL: {url}",
                        self.as_str()
                    ),
                ));
            }
            rest = &candidate[end..];
        }
        Ok(())
    }
}

const ITCH_BRIDGE_JS: &str = r#"(function () {
  "use strict";
  function fitViewport() {
    var d = document.documentElement;
    d.style.margin = "0";
    d.style.padding = "0";
    d.style.overflow = "hidden";
    d.style.width = "100%";
    d.style.height = "100%";
  }
  window.MPPortal = {
    name: "itch",
    init: function () { fitViewport(); window.addEventListener("resize", fitViewport); return Promise.resolve(); },
    gameplayStart: function () {},
    gameplayStop: function () {},
    happyTime: function () {},
    commercialBreak: function () { return Promise.resolve(); },
    rewardedBreak: function () { return Promise.resolve(false); }
  };
})();
"#;

const POKI_BRIDGE_JS: &str = r#"(function () {
  "use strict";
  function sdk() { return window.PokiSDK || null; }
  window.MPPortal = {
    name: "poki",
    init: function () { var s = sdk(); return s && s.init ? s.init() : Promise.resolve(); },
    gameplayStart: function () { var s = sdk(); if (s && s.gameplayStart) s.gameplayStart(); },
    gameplayStop: function () { var s = sdk(); if (s && s.gameplayStop) s.gameplayStop(); },
    happyTime: function (v) { var s = sdk(); if (s && s.happyTime) s.happyTime(v == null ? 1 : v); },
    commercialBreak: function () { var s = sdk(); return s && s.commercialBreak ? s.commercialBreak() : Promise.resolve(); },
    rewardedBreak: function () { var s = sdk(); return s && s.rewardedBreak ? s.rewardedBreak() : Promise.resolve(false); }
  };
})();
"#;

const CRAZYGAMES_BRIDGE_JS: &str = r#"(function () {
  "use strict";
  function sdk() { return window.CrazyGames && window.CrazyGames.SDK ? window.CrazyGames.SDK : null; }
  window.MPPortal = {
    name: "crazygames",
    init: function () { var s = sdk(); return s && s.init ? s.init() : Promise.resolve(); },
    gameplayStart: function () { var s = sdk(); if (s && s.game && s.game.gameplayStart) s.game.gameplayStart(); },
    gameplayStop: function () { var s = sdk(); if (s && s.game && s.game.gameplayStop) s.game.gameplayStop(); },
    happyTime: function () { var s = sdk(); if (s && s.game && s.game.happytime) s.game.happytime(); },
    commercialBreak: function () { var s = sdk(); return s && s.ad && s.ad.requestAd ? s.ad.requestAd("midgame") : Promise.resolve(); },
    rewardedBreak: function () { var s = sdk(); return s && s.ad && s.ad.requestAd ? s.ad.requestAd("rewarded").then(function () { return true; }, function () { return false; }) : Promise.resolve(false); }
  };
})();
"#;

const YOUTUBE_BRIDGE_JS: &str = r#"(function () {
  "use strict";
  function sdk() { return window.ytgame || null; }
  window.MPPortal = {
    name: "youtube",
    init: function () { var s = sdk(); if (s && s.game && s.game.firstFrameReady) s.game.firstFrameReady(); if (s && s.game && s.game.gameReady) s.game.gameReady(); return Promise.resolve(); },
    gameplayStart: function () {},
    gameplayStop: function () {},
    happyTime: function () {},
    commercialBreak: function () { return Promise.resolve(); },
    rewardedBreak: function () { return Promise.resolve(false); }
  };
})();
"#;

#[cfg(test)]
#[path = "portal_tests.rs"]
mod tests;
