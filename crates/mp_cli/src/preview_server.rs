//! Opt-in static HTTP preview server for `mp preview --port / --lan / --bind`.
//!
//! Binds to `127.0.0.1` by default, `0.0.0.0:<port>` with `--lan`, or an
//! explicit `--bind` IP address, and prints the URL for the actual local address.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::CliError;

#[path = "preview_server_http.rs"]
mod http;

use self::http::{content_type, sanitize_rel_path, write_method_not_allowed, write_status};

/// Default port for `mp preview --lan` / `--port`.
pub(crate) const DEFAULT_PORT: u16 = 8080;

/// Bind configuration for the local HTTP preview server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PreviewBindConfig {
    /// Listening TCP port.
    pub(crate) port: u16,
    /// When true, bind `0.0.0.0`; otherwise bind `127.0.0.1`.
    pub(crate) lan: bool,
    /// Explicit IP address to bind, overriding the loopback/LAN default.
    pub(crate) bind: Option<IpAddr>,
}

impl PreviewBindConfig {
    /// IP address selected for listening.
    pub(crate) fn bind_ip(self) -> IpAddr {
        match self.bind {
            Some(ip) => ip,
            None if self.lan => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            None => IpAddr::V4(Ipv4Addr::LOCALHOST),
        }
    }

    /// Full socket address to bind.
    pub(crate) fn bind_addr(self) -> SocketAddr {
        SocketAddr::new(self.bind_ip(), self.port)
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

fn format_socket_url(addr: SocketAddr) -> String {
    match addr {
        SocketAddr::V4(addr) => format!("http://{}:{}/", addr.ip(), addr.port()),
        SocketAddr::V6(addr) => format!("http://[{}]:{}/", addr.ip(), addr.port()),
    }
}

fn display_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        other => other,
    }
}

/// Format local and optional LAN URLs for the server's actual bound address.
pub(crate) fn format_urls(addr: SocketAddr, lan: bool, lan_ip: Option<Ipv4Addr>) -> PreviewUrls {
    let local_url = format_socket_url(SocketAddr::new(display_ip(addr.ip()), addr.port()));
    let lan_url = lan.then(|| {
        let host = lan_ip.map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), IpAddr::V4);
        format_socket_url(SocketAddr::new(host, addr.port()))
    });
    PreviewUrls { local_url, lan_url }
}

fn resolve_web_root_path(path: &Path) -> Result<PathBuf, CliError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| CliError::asset(format!("could not resolve cwd: {e}")))?
            .join(path)
    };
    if abs.join("index.html").is_file() {
        abs.canonicalize()
            .map_err(|e| CliError::asset(format!("could not resolve {}: {e}", abs.display())))?;
        return Ok(abs);
    }
    let dist_web = abs.join("dist").join("web");
    if dist_web.join("index.html").is_file() {
        dist_web.canonicalize().map_err(|e| {
            CliError::asset(format!("could not resolve {}: {e}", dist_web.display()))
        })?;
        return Ok(dist_web);
    }
    if let Some(custom) = resolve_last_web_out(&abs) {
        return Ok(custom);
    }
    Err(CliError::asset(format!(
        "no web bundle found at {} (expected index.html, dist/web/index.html, or .mp/last-web-out; run `mp build web` first)",
        path.display()
    )))
}

#[cfg_attr(not(test), allow(dead_code))]
fn resolve_web_root(path: &Path) -> Result<PathBuf, CliError> {
    let resolved = resolve_web_root_path(path)?;
    resolved
        .canonicalize()
        .map_err(|e| CliError::asset(format!("could not resolve {}: {e}", resolved.display())))
}

fn resolve_last_web_out(project_dir: &Path) -> Option<PathBuf> {
    let marker = project_dir.join(".mp").join("last-web-out");
    let raw = std::fs::read_to_string(marker).ok()?;
    let rel = raw.trim();
    if rel.is_empty() || rel.contains('\\') || rel.starts_with('/') {
        return None;
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || !rel_path
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let root_canon = project_dir.canonicalize().ok()?;
    let candidate = root_canon.join(rel_path).canonicalize().ok()?;
    if candidate.starts_with(&root_canon) && candidate.join("index.html").is_file() {
        Some(candidate)
    } else {
        None
    }
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_LINE_BYTES: u64 = 8_192;
const MAX_CONCURRENT_CLIENTS: usize = 32;

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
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
        write_status(&mut stream, "400 Bad Request");
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        write_method_not_allowed(&mut stream);
        return;
    }
    let Some(rel) = sanitize_rel_path(target) else {
        write_status(&mut stream, "400 Bad Request");
        return;
    };
    let Ok(live_root) = root.canonicalize() else {
        write_status(&mut stream, "503 Service Unavailable");
        return;
    };
    let candidate = live_root.join(rel);
    let Ok(canonical) = candidate.canonicalize() else {
        write_status(&mut stream, "404 Not Found");
        return;
    };
    if !canonical.starts_with(&live_root) || !canonical.is_file() {
        write_status(&mut stream, "403 Forbidden");
        return;
    }
    let Ok(bytes) = std::fs::read(&canonical) else {
        write_status(&mut stream, "500 Internal Server Error");
        return;
    };
    let mime = content_type(&canonical);
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nCache-Control: no-store, no-cache, must-revalidate\r\nPragma: no-cache\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    if method == "GET" {
        let _ = stream.write_all(&bytes);
    }
}

fn dispatch_client(
    root: &Arc<PathBuf>,
    active: &Arc<AtomicUsize>,
    mut stream: TcpStream,
) -> Option<std::thread::JoinHandle<()>> {
    let mut reserved = false;
    loop {
        let cur = active.load(Ordering::Acquire);
        if cur >= MAX_CONCURRENT_CLIENTS {
            break;
        }
        if active
            .compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            reserved = true;
            break;
        }
    }
    if !reserved {
        write_status(&mut stream, "503 Service Unavailable");
        return None;
    }
    let guard = ActiveGuard(Arc::clone(active));
    let root_path = Arc::clone(root);
    Some(std::thread::spawn(move || {
        let _guard = guard;
        handle_client(&root_path, stream);
    }))
}

/// Start the static preview HTTP server for a built web bundle directory.
pub(crate) fn serve_web_dir(
    path: &Path,
    port: u16,
    lan: bool,
    bind: Option<IpAddr>,
) -> Result<u8, CliError> {
    let root = Arc::new(resolve_web_root_path(path)?);
    let active = Arc::new(AtomicUsize::new(0));
    let config = PreviewBindConfig { port, lan, bind };
    let listener = TcpListener::bind(config.bind_addr())
        .map_err(|e| CliError::toolchain(format!("could not bind {}: {e}", config.bind_addr())))?;
    let actual_addr = listener.local_addr().unwrap_or_else(|_| config.bind_addr());
    let lan_ip = lan.then(detect_lan_ipv4).flatten();
    let urls = format_urls(actual_addr, lan, lan_ip);
    println!("serving {} on {}", root.display(), urls.local_url);
    if let Some(lan_url) = urls.lan_url {
        println!("LAN: {lan_url}");
    }
    for stream in listener.incoming().flatten() {
        let _ = dispatch_client(&root, &active, stream);
    }
    Ok(0)
}

#[cfg(test)]
#[path = "preview_server_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "preview_server_freshness_tests.rs"]
mod freshness_tests;
