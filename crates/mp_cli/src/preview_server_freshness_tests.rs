//! Tests for `mp preview` atomic-rebuild freshness, cache headers, MIME types, and containment.

use super::*;

fn send_raw(addr: SocketAddr, req: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(req.as_bytes()).unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    resp
}

fn spawn_requests(root: PathBuf, count: usize) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        for _ in 0..count {
            if let Ok((stream, _)) = listener.accept() {
                handle_client(&root, stream);
            }
        }
    });
    (addr, handle)
}

#[test]
fn atomic_file_overwrite_and_directory_swap_serve_fresh_bytes() {
    let base = std::env::temp_dir().join(format!("mp-preview-fresh-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dist = base.join("dist");
    let old = base.join("dist-old");
    let next = base.join("dist-next");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::create_dir_all(&next).unwrap();
    std::fs::write(dist.join("index.html"), "v1").unwrap();
    std::fs::write(next.join("index.html"), "v3-swap").unwrap();

    let (addr, server) = spawn_requests(dist.clone(), 3);

    let r1 = send_raw(addr, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r1.starts_with("HTTP/1.1 200 OK"), "{r1}");
    assert!(r1.ends_with("v1"), "{r1}");

    // Atomic file overwrite inside the same directory.
    let tmp = dist.join("index.html.tmp");
    std::fs::write(&tmp, "v2-file").unwrap();
    std::fs::rename(&tmp, dist.join("index.html")).unwrap();
    let r2 = send_raw(addr, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r2.starts_with("HTTP/1.1 200 OK"), "{r2}");
    assert!(r2.ends_with("v2-file"), "{r2}");

    // Atomic directory swap while the server keeps running.
    std::fs::rename(&dist, &old).unwrap();
    std::fs::rename(&next, &dist).unwrap();
    let r3 = send_raw(addr, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(r3.starts_with("HTTP/1.1 200 OK"), "{r3}");
    assert!(r3.ends_with("v3-swap"), "{r3}");

    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn cache_headers_mime_types_head_parity_query_stripping_and_405() {
    let dir = std::env::temp_dir().join(format!("mp-preview-mime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.wasm"), b"\x00asm\x01\x00\x00\x00").unwrap();
    std::fs::write(dir.join("app.mjs"), "export default 1;").unwrap();
    std::fs::write(dir.join("meta.json"), "{}").unwrap();

    let (addr, server) = spawn_requests(dir.clone(), 5);

    let get_wasm = send_raw(
        addr,
        "GET /app.wasm?v=1 HTTP/1.1\r\nHost: localhost\r\nIf-None-Match: \"stale\"\r\n\r\n",
    );
    assert!(get_wasm.starts_with("HTTP/1.1 200 OK"), "{get_wasm}");
    assert!(
        get_wasm.contains("Content-Type: application/wasm\r\n"),
        "{get_wasm}"
    );
    assert!(
        get_wasm.contains("Cache-Control: no-store, no-cache, must-revalidate\r\n"),
        "{get_wasm}"
    );
    assert!(get_wasm.contains("Pragma: no-cache\r\n"), "{get_wasm}");
    assert!(
        !get_wasm.contains("ETag:") && !get_wasm.contains("304"),
        "{get_wasm}"
    );
    assert!(get_wasm.contains("Content-Length: 8\r\n"), "{get_wasm}");

    let head_wasm = send_raw(
        addr,
        "HEAD /app.wasm?v=2 HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert!(head_wasm.starts_with("HTTP/1.1 200 OK"), "{head_wasm}");
    assert!(
        head_wasm.contains("Content-Type: application/wasm\r\n"),
        "{head_wasm}"
    );
    assert!(head_wasm.contains("Content-Length: 8\r\n"), "{head_wasm}");
    assert!(head_wasm.ends_with("\r\n\r\n"), "{head_wasm}");

    let mjs = send_raw(addr, "GET /app.mjs HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        mjs.contains("Content-Type: text/javascript; charset=utf-8\r\n"),
        "{mjs}"
    );
    let json = send_raw(addr, "GET /meta.json HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        json.contains("Content-Type: application/json; charset=utf-8\r\n"),
        "{json}"
    );

    let post = send_raw(addr, "POST / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        post.starts_with("HTTP/1.1 405 Method Not Allowed"),
        "{post}"
    );
    assert!(post.contains("Allow: GET, HEAD\r\n"), "{post}");

    server.join().unwrap();

    for (file, expected) in [
        ("a.html", "text/html; charset=utf-8"),
        ("a.js", "text/javascript; charset=utf-8"),
        ("a.mjs", "text/javascript; charset=utf-8"),
        ("a.wasm", "application/wasm"),
        ("a.json", "application/json; charset=utf-8"),
        ("a.css", "text/css; charset=utf-8"),
        ("a.png", "image/png"),
        ("a.svg", "image/svg+xml"),
        ("a.ico", "image/x-icon"),
        ("a.ogg", "audio/ogg"),
        ("a.wav", "audio/wav"),
        ("a.mp3", "audio/mpeg"),
        ("a.txt", "text/plain; charset=utf-8"),
    ] {
        assert_eq!(content_type(Path::new(file)), expected, "{file}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encoded_traversal_and_backslash_requests_are_rejected() {
    let dir = std::env::temp_dir().join(format!("mp-preview-trav-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "ok").unwrap();

    let paths = [
        "/%2e%2e/secret",
        "/%2E%2E/secret",
        "/%2f..%2fsecret",
        "/%5c..%5csecret",
        "/assets/a\\b",
        "/assets/a%00b",
    ];
    let (addr, server) = spawn_requests(dir.clone(), paths.len());
    for target in paths {
        let resp = send_raw(
            addr,
            &format!("GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n"),
        );
        assert!(
            resp.starts_with("HTTP/1.1 400 Bad Request")
                || resp.starts_with("HTTP/1.1 403 Forbidden")
                || resp.starts_with("HTTP/1.1 404 Not Found"),
            "{target} -> {resp}"
        );
    }
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn symlink_escaping_root_is_rejected() {
    let base = std::env::temp_dir().join(format!("mp-preview-sym-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("dist");
    std::fs::create_dir_all(&root).unwrap();
    let secret = base.join("secret.txt");
    std::fs::write(&secret, "TOPSECRET").unwrap();
    std::fs::write(root.join("index.html"), "ok").unwrap();
    std::os::unix::fs::symlink(&secret, root.join("escape.txt")).unwrap();

    let (addr, server) = spawn_requests(root.clone(), 1);
    let resp = send_raw(addr, "GET /escape.txt HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(
        resp.starts_with("HTTP/1.1 403 Forbidden"),
        "expected 403 for symlink escape, got {resp}"
    );
    assert!(!resp.contains("TOPSECRET"), "{resp}");
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(windows)]
#[test]
fn windows_drive_and_backslash_traversal_are_rejected() {
    assert!(sanitize_rel_path("/C:/Windows/win.ini").is_none());
    assert!(sanitize_rel_path("/..\\secret").is_none());
}
