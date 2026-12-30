//! Linux desktop development library probes (`pkg-config`, ALSA, Wayland, X11/XCB).

use serde_json::{Value, json};

/// Informational Linux build dependency status (never fails headless CI).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LinuxDesktopProbes {
    pub pkg_config_ok: Option<bool>,
    pub alsa_ok: Option<bool>,
    pub wayland_ok: Option<bool>,
    pub x11_ok: Option<bool>,
}

impl LinuxDesktopProbes {
    /// Collect probes on Linux; return all `None` on other operating systems.
    #[cfg(target_os = "linux")]
    pub(crate) fn probe() -> Self {
        use std::process::Command;
        let has_pkg_config = Command::new("pkg-config")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        let exists = |name: &str| {
            has_pkg_config
                && Command::new("pkg-config")
                    .args(["--exists", name])
                    .output()
                    .is_ok_and(|o| o.status.success())
        };
        Self {
            pkg_config_ok: Some(has_pkg_config),
            alsa_ok: Some(exists("alsa")),
            wayland_ok: Some(exists("wayland-client")),
            x11_ok: Some(exists("x11") || exists("xcb")),
        }
    }

    /// Collect probes on non-Linux hosts (always `None`).
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn probe() -> Self {
        Self::default()
    }

    /// Emit actionable Debian/Ubuntu, Fedora, and Arch install hints for missing deps.
    pub(crate) fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.pkg_config_ok == Some(false) {
            out.push(
                "pkg-config not found (needed for Linux desktop probes/builds): \
                 Debian/Ubuntu: sudo apt install pkg-config | \
                 Fedora: sudo dnf install pkgconf-pkg-config | \
                 Arch: sudo pacman -S pkgconf"
                    .to_owned(),
            );
        }
        if self.alsa_ok == Some(false) {
            out.push(
                "ALSA development headers not found (needed for Linux desktop audio): \
                 Debian/Ubuntu: sudo apt install libasound2-dev pkg-config | \
                 Fedora: sudo dnf install alsa-lib-devel pkgconf-pkg-config | \
                 Arch: sudo pacman -S alsa-lib pkgconf"
                    .to_owned(),
            );
        }
        if self.wayland_ok == Some(false) {
            out.push(
                "Wayland client headers not found (needed for Linux Wayland preview): \
                 Debian/Ubuntu: sudo apt install libwayland-dev libxkbcommon-dev | \
                 Fedora: sudo dnf install wayland-devel libxkbcommon-devel | \
                 Arch: sudo pacman -S wayland libxkbcommon"
                    .to_owned(),
            );
        }
        if self.x11_ok == Some(false) {
            out.push(
                "X11/XCB development headers not found (needed for Linux X11 preview): \
                 Debian/Ubuntu: sudo apt install libx11-dev libxcb1-dev | \
                 Fedora: sudo dnf install libX11-devel libxcb-devel | \
                 Arch: sudo pacman -S libx11 libxcb"
                    .to_owned(),
            );
        }
        out
    }

    /// Insert populated probe booleans into the `mp doctor --json` payload.
    pub(crate) fn insert_json(&self, report: &mut Value) {
        if let Some(ok) = self.pkg_config_ok {
            report["pkg_config_ok"] = json!(ok);
        }
        if let Some(ok) = self.alsa_ok {
            report["alsa_ok"] = json!(ok);
        }
        if let Some(ok) = self.wayland_ok {
            report["wayland_ok"] = json!(ok);
        }
        if let Some(ok) = self.x11_ok {
            report["x11_ok"] = json!(ok);
        }
    }

    /// Format a compact single-line summary for human-readable `mp doctor` output.
    pub(crate) fn summary_line(&self) -> Option<String> {
        let label = |name: &str, status: Option<bool>| match status {
            Some(true) => Some(format!("{name}=ok")),
            Some(false) => Some(format!("{name}=missing")),
            None => None,
        };
        let parts: Vec<String> = [
            label("pkg-config", self.pkg_config_ok),
            label("alsa", self.alsa_ok),
            label("wayland", self.wayland_ok),
            label("x11", self.x11_ok),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_include_debian_fedora_and_arch_packages() {
        let missing = LinuxDesktopProbes {
            pkg_config_ok: Some(false),
            alsa_ok: Some(false),
            wayland_ok: Some(false),
            x11_ok: Some(false),
        };
        let warnings = missing.warnings();
        assert_eq!(warnings.len(), 4);
        for needle in [
            "libasound2-dev",
            "alsa-lib-devel",
            "libwayland-dev",
            "wayland-devel",
            "libx11-dev",
            "libX11-devel",
            "pkgconf-pkg-config",
            "pacman -S",
        ] {
            assert!(
                warnings.iter().any(|w| w.contains(needle)),
                "missing package hint `{needle}` in {warnings:?}"
            );
        }
        let mut payload = json!({});
        missing.insert_json(&mut payload);
        assert_eq!(payload["pkg_config_ok"], false);
        assert_eq!(payload["alsa_ok"], false);
        assert_eq!(payload["wayland_ok"], false);
        assert_eq!(payload["x11_ok"], false);
        assert_eq!(
            missing.summary_line().as_deref(),
            Some("pkg-config=missing alsa=missing wayland=missing x11=missing")
        );
    }

    #[test]
    fn non_linux_none_probes_emit_no_warnings_or_json_keys() {
        let none = LinuxDesktopProbes::default();
        assert!(none.warnings().is_empty());
        assert_eq!(none.summary_line(), None);
        let mut payload = json!({});
        none.insert_json(&mut payload);
        assert!(payload.as_object().unwrap().is_empty());
    }
}
