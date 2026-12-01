//! The built-in limits that make the server safe without a reverse proxy:
//! header timeout, idle connections, a connection cap and a body idle timeout.

use std::sync::Arc;
use std::time::Duration;

use scormcraft_server::{app, serve, AppState, Config, ServeConfig, Signup};
use scormcraft_store::{Database, LocalBlobStore};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// A server on a spare port of its own; returns its address.
async fn start(config: Config, serve_config: ServeConfig) -> (std::net::SocketAddr, tempfile::TempDir) {
    let db = Database::in_memory().await.unwrap();
    let media = tempfile::tempdir().unwrap();
    let state = AppState::new(db, Arc::new(LocalBlobStore::new(media.path())), config).with_builtin_packs(vec![]);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, app(state), serve_config));
    (addr, media)
}

/// Read until the peer closes or `within` passes. `Some(bytes)` if it closed.
async fn read_to_close(s: &mut TcpStream, within: Duration) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    let end = tokio::time::Instant::now() + within;
    loop {
        match tokio::time::timeout_at(end, s.read(&mut buf)).await {
            Err(_) => return None,
            Ok(Ok(0)) | Ok(Err(_)) => return Some(out),
            Ok(Ok(n)) => out.extend_from_slice(&buf[..n]),
        }
    }
}

const HEALTH: &[u8] = b"GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n";

#[tokio::test]
async fn a_normal_request_is_served() {
    let (addr, _m) = start(Config::default(), ServeConfig::default()).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
    let got = read_to_close(&mut s, Duration::from_secs(5)).await.expect("closed after the response");
    assert!(String::from_utf8_lossy(&got).starts_with("HTTP/1.1 200"), "{}", String::from_utf8_lossy(&got));
}

#[tokio::test]
async fn a_client_that_never_finishes_its_headers_is_disconnected() {
    let (addr, _m) = start(Config::default(), ServeConfig { header_timeout: Duration::from_millis(300), max_connections: 64, ..ServeConfig::default() }).await;
    let mut slow = TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nX-a: ").await.unwrap();
    let started = tokio::time::Instant::now();
    assert!(read_to_close(&mut slow, Duration::from_secs(5)).await.is_some(), "the server should have closed it");
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    // And the server is fine for everyone else.
    let mut ok = TcpStream::connect(addr).await.unwrap();
    ok.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
    assert!(String::from_utf8_lossy(&read_to_close(&mut ok, Duration::from_secs(5)).await.unwrap()).contains("200 OK"));
}

#[tokio::test]
async fn an_idle_connection_is_closed() {
    let (addr, _m) = start(Config::default(), ServeConfig { header_timeout: Duration::from_millis(300), max_connections: 64, ..ServeConfig::default() }).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    // Sends nothing at all.
    assert!(read_to_close(&mut s, Duration::from_secs(5)).await.is_some());
    // Or one request, then silence on a kept-alive connection.
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(HEALTH).await.unwrap();
    let got = read_to_close(&mut s, Duration::from_secs(5)).await.expect("closed after the idle wait");
    assert!(String::from_utf8_lossy(&got).contains("200 OK"));
}

#[tokio::test]
async fn only_so_many_connections_are_open_at_once() {
    let (addr, _m) = start(Config::default(), ServeConfig { header_timeout: Duration::from_secs(60), max_connections: 2, ..ServeConfig::default() }).await;
    // Two silent connections take both places.
    let first = TcpStream::connect(addr).await.unwrap();
    let second = TcpStream::connect(addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // A third is not served while they stay (the kernel queues it).
    let mut third = TcpStream::connect(addr).await.unwrap();
    third.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").await.unwrap();
    assert!(read_to_close(&mut third, Duration::from_millis(500)).await.is_none(), "served past the cap");
    // One leaves, and the third is let in and answered.
    drop(first);
    let got = read_to_close(&mut third, Duration::from_secs(5)).await.expect("served once a place was free");
    assert!(String::from_utf8_lossy(&got).contains("200 OK"), "{}", String::from_utf8_lossy(&got));
    drop(second);
}

#[tokio::test]
async fn a_request_body_that_stops_arriving_is_cut_off() {
    let config = Config { signup: Signup::Open, body_idle_timeout: Duration::from_millis(300), ..Config::default() };
    let (addr, _m) = start(config, ServeConfig::default()).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    // Promises 1,000 bytes, sends 10, then goes quiet.
    s.write_all(b"POST /api/v1/auth/login HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{\"email\":").await.unwrap();
    let started = tokio::time::Instant::now();
    let got = read_to_close(&mut s, Duration::from_secs(5)).await;
    assert!(got.is_some(), "the stalled request should not be waited on for ever");
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    assert!(started.elapsed() >= Duration::from_millis(250), "cut off before the idle time: {:?}", started.elapsed());
    let text = String::from_utf8_lossy(&got.unwrap()).into_owned();
    assert!(text.is_empty() || text.starts_with("HTTP/1.1 4"), "an error, not a success: {text}");
}

#[tokio::test]
async fn a_slow_but_steady_upload_is_not_cut_off() {
    let config = Config { body_idle_timeout: Duration::from_millis(400), ..Config::default() };
    let (addr, _m) = start(config, ServeConfig::default()).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    let body = br#"{"email":"a@example.com","password":"x"}"#;
    s.write_all(format!("POST /api/v1/auth/login HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).await.unwrap();
    // Chunks 150 ms apart: longer than 400 ms in all, never idle for 400 ms.
    for chunk in body.chunks(2) {
        s.write_all(chunk).await.unwrap();
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let got = read_to_close(&mut s, Duration::from_secs(5)).await.expect("answered");
    let text = String::from_utf8_lossy(&got);
    // Wrong credentials: a real answer (401), not a timeout.
    assert!(text.starts_with("HTTP/1.1 401"), "{text}");
}

#[tokio::test]
async fn a_request_body_trickling_in_too_slowly_is_cut_off() {
    // The idle timeout never fires (a byte every 200 ms), the rate floor does.
    let config = Config { signup: Signup::Open, body_idle_timeout: Duration::from_secs(30), ..Config::default() };
    let serve_config = ServeConfig { min_body_rate: 1000, body_grace: Duration::from_millis(600), ..ServeConfig::default() };
    let (addr, _m) = start(config, serve_config).await;
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(b"POST /api/v1/auth/login HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n").await.unwrap();
    let started = tokio::time::Instant::now();
    let mut closed = false;
    for _ in 0..40 {
        if s.write_all(b"{").await.is_err() {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut b = [0u8; 256];
        if let Ok(Ok(0)) = tokio::time::timeout(Duration::from_millis(1), s.read(&mut b)).await {
            closed = true;
            break;
        }
    }
    let _ = closed;
    assert!(started.elapsed() < Duration::from_secs(6), "still held after {:?}", started.elapsed());
    let got = read_to_close(&mut s, Duration::from_secs(3)).await;
    assert!(got.is_some(), "the trickling request should have been dropped");
}

#[tokio::test]
async fn one_address_cannot_take_every_connection() {
    let serve_config = ServeConfig { header_timeout: Duration::from_secs(60), max_connections_per_ip: 2, ..ServeConfig::default() };
    let (addr, _m) = start(Config::default(), serve_config).await;
    let _a = TcpStream::connect(addr).await.unwrap();
    let _b = TcpStream::connect(addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut third = TcpStream::connect(addr).await.unwrap();
    let _ = third.write_all(HEALTH).await;
    let got = read_to_close(&mut third, Duration::from_secs(3)).await;
    assert!(got.is_some_and(|g| g.is_empty()), "the third connection from one address is closed unserved");
}
