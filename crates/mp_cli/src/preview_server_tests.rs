//! Unit tests for `preview_server` binding, percent-decoding, and traversal rejection.

use super::*;

#[test]
fn default_binds_loopback_and_lan_binds_all_interfaces() {
    let local = PreviewBindConfig {
        port: 8080,
        lan: false,
    };
    assert_eq!(local.bind_host(), "127.0.0.1");
    assert_eq!(local.bind_addr(), "127.0.0.1:8080");
    let local_urls = format_urls(8080, false, Some(Ipv4Addr::new(192, 168, 1, 10)));
    assert_eq!(local_urls.local_url, "http://127.0.0.1:8080/");
    assert_eq!(local_urls.lan_url, None);

    let lan = PreviewBindConfig {
        port: 9000,
        lan: true,
    };
    assert_eq!(lan.bind_host(), "0.0.0.0");
    assert_eq!(lan.bind_addr(), "0.0.0.0:9000");
    let lan_urls = format_urls(9000, true, Some(Ipv4Addr::new(192, 168, 1, 10)));
    assert_eq!(lan_urls.local_url, "http://127.0.0.1:9000/");
    assert_eq!(
        lan_urls.lan_url.as_deref(),
        Some("http://192.168.1.10:9000/")
    );
    let fallback = format_urls(9000, true, None);
    assert_eq!(fallback.lan_url.as_deref(), Some("http://0.0.0.0:9000/"));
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
