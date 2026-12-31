//! Unit tests for `preview_server` binding, percent-decoding, and traversal rejection.

use super::*;

#[test]
fn default_binds_loopback_and_lan_binds_all_interfaces() {
    let local = PreviewBindConfig {
        port: 8080,
        lan: false,
        bind: None,
    };
    assert_eq!(local.bind_ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_eq!(
        local.bind_addr(),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 8080)
    );
    let local_urls = format_urls(
        local.bind_addr(),
        false,
        Some(Ipv4Addr::new(192, 168, 1, 10)),
    );
    assert_eq!(local_urls.local_url, "http://127.0.0.1:8080/");
    assert_eq!(local_urls.lan_url, None);

    let lan = PreviewBindConfig {
        port: 9000,
        lan: true,
        bind: None,
    };
    assert_eq!(lan.bind_ip(), IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    assert_eq!(
        lan.bind_addr(),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 9000)
    );
    let lan_urls = format_urls(lan.bind_addr(), true, Some(Ipv4Addr::new(192, 168, 1, 10)));
    assert_eq!(lan_urls.local_url, "http://127.0.0.1:9000/");
    assert_eq!(
        lan_urls.lan_url.as_deref(),
        Some("http://192.168.1.10:9000/")
    );
    let fallback = format_urls(lan.bind_addr(), true, None);
    assert_eq!(fallback.lan_url.as_deref(), Some("http://0.0.0.0:9000/"));

    let explicit = PreviewBindConfig {
        port: 9000,
        lan: false,
        bind: Some(IpAddr::V6(Ipv6Addr::LOCALHOST)),
    };
    assert_eq!(
        explicit.bind_addr(),
        SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 9000)
    );
    let explicit_urls = format_urls(explicit.bind_addr(), false, None);
    assert_eq!(explicit_urls.local_url, "http://[::1]:9000/");
    assert_eq!(explicit_urls.lan_url, None);
}

#[test]
fn static_handler_decodes_spaces_and_rejects_encoded_traversal() {
    let dir = std::env::temp_dir().join(format!("mp-preview-srv-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>ok</h1>").unwrap();
    std::fs::write(dir.join("assets/my sprite.png"), b"PNGDATA").unwrap();
    let root = dir.canonicalize().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let root_clone = root.clone();
    let requests = [
        (
            "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 200 OK",
            "<h1>ok</h1>",
        ),
        (
            "GET /assets/my%20sprite.png HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 200 OK",
            "PNGDATA",
        ),
        (
            "GET /../secret HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
        (
            "GET /%2e%2e/secret HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
        (
            "GET /assets/%2e%2e/secret HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
        (
            "GET /assets%2f..%2fsecret HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
        (
            "GET /assets/a%00b HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
        (
            "GET /assets/%ZZ HTTP/1.1\r\nHost: localhost\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
            "",
        ),
    ];
    let server = std::thread::spawn(move || {
        for _ in 0..requests.len() {
            if let Ok((stream, _)) = listener.accept() {
                handle_client(&root_clone, stream);
            }
        }
    });

    for (req, expected_status, expected_suffix) in requests {
        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        client.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with(expected_status), "{req} -> {resp}");
        assert!(resp.ends_with(expected_suffix), "{req} -> {resp}");
    }

    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_requests_and_atomic_swap_serve_fresh_bundle_with_no_store() {
    let base = std::env::temp_dir().join(format!("mp-preview-swap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let web_dir = base.join("web");
    let backup_dir = base.join("web-old");
    let next_dir = base.join("web-next");
    std::fs::create_dir_all(&web_dir).unwrap();
    std::fs::write(web_dir.join("index.html"), "<h1>v1</h1>").unwrap();
    std::fs::create_dir_all(&next_dir).unwrap();
    std::fs::write(next_dir.join("index.html"), "<h1>v2</h1>").unwrap();

    let root = Arc::new(web_dir.clone());
    let active = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let srv_root = Arc::clone(&root);
    let srv_active = Arc::clone(&active);
    let server = std::thread::spawn(move || {
        let mut handles = Vec::new();
        for _ in 0..9 {
            if let Ok((stream, _)) = listener.accept()
                && let Some(h) = dispatch_client(&srv_root, &srv_active, stream)
            {
                handles.push(h);
            }
        }
        for h in handles {
            let _ = h.join();
        }
    });

    let mut clients = Vec::new();
    for _ in 0..8 {
        clients.push(std::thread::spawn(move || {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
            assert!(resp.contains("Cache-Control: no-store"), "{resp}");
            assert!(resp.ends_with("<h1>v1</h1>"), "{resp}");
        }));
    }
    for c in clients {
        c.join().unwrap();
    }

    // Simulate atomic `mp build web` directory swap while server stays alive.
    std::fs::rename(&web_dir, &backup_dir).unwrap();
    std::fs::rename(&next_dir, &web_dir).unwrap();

    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
    assert!(resp.contains("Cache-Control: no-store"), "{resp}");
    assert!(resp.ends_with("<h1>v2</h1>"), "{resp}");

    server.join().unwrap();
    assert_eq!(active.load(Ordering::Acquire), 0);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn resolve_web_root_discovers_last_web_out_and_rejects_escape() {
    let base = std::env::temp_dir().join(format!("mp-preview-last-out-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let custom = base.join("custom").join("web");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(custom.join("index.html"), "<h1>custom</h1>").unwrap();
    std::fs::create_dir_all(base.join(".mp")).unwrap();
    std::fs::write(base.join(".mp/last-web-out"), "custom/web\n").unwrap();

    let resolved = resolve_web_root(&base).unwrap();
    assert_eq!(resolved, custom.canonicalize().unwrap());

    std::fs::write(base.join(".mp/last-web-out"), "../escape\n").unwrap();
    assert!(resolve_web_root(&base).is_err());

    let _ = std::fs::remove_dir_all(&base);
}
