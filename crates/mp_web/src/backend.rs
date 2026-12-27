//! Browser rendering backend selection shared by host options and manifests.

use std::fmt;

use serde::{Deserialize, Serialize};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use crate::bundle::{BundleManifest, WebOptions};

/// Requested browser rendering backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebBackend {
    #[default]
    #[serde(rename = "auto")]
    /// Auto variant.
    Auto,
    #[serde(rename = "webgpu")]
    /// Web GPU variant.
    WebGpu,
    #[serde(rename = "webgl2")]
    /// Web gl2 variant.
    WebGl2,
}

impl WebBackend {
    /// Borrow as string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::WebGpu => "webgpu",
            Self::WebGl2 => "webgl2",
        }
    }
}

impl fmt::Display for WebBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Resolve the effective backend from explicit options or the manifest.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) fn selected_backend(options: &WebOptions, manifest: &BundleManifest) -> WebBackend {
    if options.backend != WebBackend::Auto {
        options.backend
    } else {
        manifest.backend
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
impl From<WebBackend> for mp_render::BrowserBackend {
    fn from(backend: WebBackend) -> Self {
        match backend {
            WebBackend::Auto => Self::Auto,
            WebBackend::WebGpu => Self::WebGpu,
            WebBackend::WebGl2 => Self::WebGl2,
        }
    }
}
