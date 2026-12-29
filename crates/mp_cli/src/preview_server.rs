//! Opt-in static HTTP preview server for `mp preview --port / --lan`.
//!
//! Binds strictly to `127.0.0.1` by default. Only when `--lan` is passed does
//! it bind to `0.0.0.0:<port>` and print a non-loopback local IPv4 URL hint.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use crate::CliError;

/// Default port for `mp preview --lan` / `--port`.
pub(crate) const DEFAULT_PORT: u16 = 8080;

/// Bind configuration for the local HTTP preview server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreviewBindConfig {
    /// Listening TCP port.
    pub(crate) port: u16,
    /// When true, bind `0.0.0.0`; otherwise bind `127.0.0.1`.
    pub(crate) lan: bool,
}

impl PreviewBindConfig {
    /// Host IP string to bind.
    pub(crate) fn bind_host(self) -> &'static str {
        if self.lan { "0.0.0.0" } else { "127.0.0.1" }
    }

    /// Full `host:port` socket address string.
    pub(crate) fn bind_addr(self) -> String {
        format!("{}:{}", self.bind_host(), self.port)
    }
}

/// Formatted local and optional LAN preview URLs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreviewUrls {
    /// Always points to loopback `127.0.0.1`.
    pub(crate) local_url: String,
    /// Present only when `--lan` is enabled.
    pub(crate) lan_url: Option<String>,
}

/// Best-effort local non-loopback IPv4 address (sends zero packets).
pub(crate) fn detect_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = sock.connect("192.0.2.1:80");
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// Format local and optional LAN URLs without mutating network state.
pub(crate) fn format_urls(port: u16, lan: bool, lan_ip: Option<Ipv4Addr>) -> PreviewUrls {
    let local_url = format!("http://127.0.0.1:{port}/");
    let lan_url = lan.then(|| {
        let host = lan_ip.map_or_else(|| "0.0.0.0".to_owned(), |ip| ip.to_string());
        format!("http://{host}:{port}/")
    });
    PreviewUrls { local_url, lan_url }
}

fn resolve_web_root(path: &Path) -> Result<PathBuf, CliError> {
    if path.join("index.html").is_file() {
        return path
            .canonicalize()
            .map_err(|e| CliError::asset(format!("could not resolve {}: {e}", path.display())));
    }
    let dist_web = path.join("dist").join("web");
    if dist_web.join("index.html").is_file() {
        return dist_web.canonicalize().map_err(|e| {
            CliError::asset(format!("could not resolve {}: {e}", dist_web.display()))
        });
    }
    Err(CliError::asset(format!(
        "no web bundle found at {} (expected index.html or dist/web/index.html; run `mp build web` first)",
        path.display()
    )))
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_LINE_BYTES: u64 = 8_192;

fn percent_decode_segment(seg: &str) -> Option<String> {
    let bytes = seg.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1)?;
            let lo = bytes.get(i + 2)?;
            let hex = [*hi, *lo];
            let s = core::str::from_utf8(&hex).ok()?;
            let val = u8::from_str_radix(s, 16).ok()?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn sanitize_rel_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.split('?').next()?.split('#').next()?;
    let rel = trimmed.trim_start_matches('/');
    if rel.is_empty() {
        return Some(PathBuf::from("index.html"));
    }
    let mut out = PathBuf::new();
    for seg in rel.split('/') {
        let decoded = percent_decode_segment(seg)?;
        if decoded.is_empty() || decoded == "." || decoded == ".." {
            return None;
        }
        if decoded
            .bytes()
            .any(|b| b == b'/' || b == b'\\' || b < 0x20 || b == 0x7f)
        {
            return None;
        }
        let mut comps = Path::new(&decoded).components();
        match (comps.next(), comps.next()) {
            (Some(Component::Normal(part)), None) => out.push(part),
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        _ => "application/octet-stream",
    }
}

fn handle_client(root: &Path, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned.take(MAX_REQUEST_LINE_BYTES));
    let mut line = String::new();
    let Ok(n) = reader.read_line(&mut line) else {
        return;
    };
    if n == 0 {
        return;
    }
    if !line.ends_with('\n') && n as u64 >= MAX_REQUEST_LINE_BYTES {
        let _ = write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        let _ = write!(
            stream,
            "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    }
    let Some(rel) = sanitize_rel_path(target) else {
        let _ = write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    };
    let candidate = root.join(rel);
    let Ok(canonical) = candidate.canonicalize() else {
        let _ = write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    };
    if !canonical.starts_with(root) || !canonical.is_file() {
        let _ = write!(
            stream,
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    }
    let Ok(bytes) = std::fs::read(&canonical) else {
        let _ = write!(
            stream,
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
        );
        return;
    };
    let mime = content_type(&canonical);
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    if method == "GET" {
        let _ = stream.write_all(&bytes);
    }
}

/// Start the static preview HTTP server for a built web bundle directory.
pub(crate) fn serve_web_dir(path: &Path, port: u16, lan: bool) -> Result<u8, CliError> {
    let root = resolve_web_root(path)?;
    let config = PreviewBindConfig { port, lan };
    let listener = TcpListener::bind(config.bind_addr())
        .map_err(|e| CliError::toolchain(format!("could not bind {}: {e}", config.bind_addr())))?;
    let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let lan_ip = lan.then(detect_lan_ipv4).flatten();
    let urls = format_urls(actual_port, lan, lan_ip);
    println!("serving {} on {}", root.display(), urls.local_url);
    if let Some(lan_url) = urls.lan_url {
        println!("LAN: {lan_url}");
    }
    for stream in listener.incoming().flatten() {
        handle_client(&root, stream);
    }
    Ok(0)
}

#[cfg(test)]
#[path = "preview_server_tests.rs"]
mod tests;
