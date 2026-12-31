//! End-to-end tests against a real server on 127.0.0.1 (ephemeral port).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use server::{ActionResult, ServerConfig, ServerHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
struct Streak {
    current: u32,
    pb: u32,
    total: u32,
    escapes: u32,
}

/// Server + a minimal "core": escape/death update the watch channel.
async fn spawn(token: Option<&str>) -> (ServerHandle, Arc<Mutex<Vec<String>>>) {
    let (tx, rx) = watch::channel(Streak { current: 5, pb: 5, total: 12, escapes: 11 });
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    let handler: server::ActionHandler = Arc::new(move |name: &str| {
        seen2.lock().unwrap().push(name.to_string());
        match name {
            "escape" => {
                tx.send_modify(|s| {
                    s.current += 1;
                    s.pb = s.pb.max(s.current);
                    s.total += 1;
                    s.escapes += 1;
                });
                ActionResult::Accepted
            }
            "death" => {
                tx.send_modify(|s| {
                    s.current = 0;
                    s.total += 1;
                });
                ActionResult::Accepted
            }
            _ => ActionResult::Unknown,
        }
    });
    let cfg = ServerConfig { port: 0, port_search: 0, token: token.map(Into::into) };
    (server::start(cfg, rx, handler).await.expect("start"), seen)
}

struct Resp {
    status: u16,
    headers: String,
    body: String,
}

/// Raw HTTP/1.1 request (keeps tests free of an HTTP client dependency).
async fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> Resp {
    let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: 0\r\n");
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        req.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.split_whitespace().nth(1).unwrap_or("0").parse().unwrap_or(0);
    Resp { status, headers: head.to_ascii_lowercase(), body: body.to_string() }
}

async fn post_action(port: u16, name: &str, headers: &[(&str, &str)]) -> Resp {
    http(port, "POST", &format!("/api/action/{name}"), headers).await
}

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

async fn ws_connect(port: u16, query: &str, origin: Option<&str>) -> Result<Ws, tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{port}/ws{query}").into_client_request().unwrap();
    if let Some(o) = origin {
        req.headers_mut().insert("origin", o.parse().unwrap());
    }
    tokio_tungstenite::connect_async(req).await.map(|(ws, _)| ws)
}

async fn next_state(ws: &mut Ws) -> serde_json::Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .expect("timeout waiting for ws message")
            .expect("stream ended")
            .expect("ws error");
        if let tungstenite::Message::Text(t) = msg {
            let v: serde_json::Value = serde_json::from_str(&t).unwrap();
            assert_eq!(v["type"], "state");
            return v["data"].clone();
        }
    }
}

fn ws_status(err: tungstenite::Error) -> u16 {
    match err {
        tungstenite::Error::Http(resp) => resp.status().as_u16(),
        other => panic!("expected HTTP error, got {other:?}"),
    }
}

#[tokio::test]
async fn ws_initial_state_then_update_after_post() {
    let (srv, _) = spawn(None).await;
    let port = srv.port();
    let mut ws = ws_connect(port, "", None).await.expect("connect");
    let first = next_state(&mut ws).await;
    assert_eq!(first["current"], 5);
    assert_eq!(first["total"], 12);

    let r = post_action(port, "escape", &[("Content-Type", "application/json")]).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let upd = next_state(&mut ws).await;
    assert_eq!(upd["current"], 6);
    assert_eq!(upd["pb"], 6);
    assert_eq!(upd["total"], 13);

    let r = post_action(port, "death", &[("X-Overlay-Action", "1")]).await;
    assert_eq!(r.status, 200);
    let upd = next_state(&mut ws).await;
    assert_eq!(upd["current"], 0);
    assert_eq!(upd["total"], 14);

    // second client gets the current state immediately
    let mut ws2 = ws_connect(port, "", Some(&format!("http://localhost:{port}"))).await.expect("own origin");
    assert_eq!(next_state(&mut ws2).await["total"], 14);
    srv.shutdown().await;
}

#[tokio::test]
async fn ws_rejects_foreign_origin() {
    let (srv, _) = spawn(None).await;
    let port = srv.port();
    for origin in ["https://evil.example", "null", "http://127.0.0.1:1"] {
        let err = ws_connect(port, "", Some(origin)).await.expect_err("must fail");
        assert_eq!(ws_status(err), 403, "origin {origin}");
    }
    assert!(ws_connect(port, "", Some(&format!("http://127.0.0.1:{port}"))).await.is_ok());
    srv.shutdown().await;
}

#[tokio::test]
async fn post_checks_origin_and_content_type() {
    let (srv, seen) = spawn(None).await;
    let port = srv.port();
    let r = post_action(port, "escape", &[("Content-Type", "application/json"), ("Origin", "https://evil.example")]).await;
    assert_eq!(r.status, 403);
    for ct in ["text/plain", "application/x-www-form-urlencoded", "multipart/form-data; boundary=x"] {
        let r = post_action(port, "escape", &[("Content-Type", ct)]).await;
        assert_eq!(r.status, 415, "content type {ct}");
    }
    let r = post_action(port, "escape", &[]).await;
    assert_eq!(r.status, 415, "no content type");
    // nothing above reached the action handler
    assert!(seen.lock().unwrap().is_empty());

    let own = format!("http://127.0.0.1:{port}");
    let r = post_action(port, "escape", &[("Content-Type", "application/json"), ("Origin", &own)]).await;
    assert_eq!(r.status, 200);
    let r = post_action(port, "nope", &[("Content-Type", "application/json")]).await;
    assert_eq!(r.status, 404);
    assert_eq!(*seen.lock().unwrap(), vec!["escape".to_string(), "nope".to_string()]);
    // GET on the action route is not allowed
    let r = http(port, "GET", "/api/action/escape", &[]).await;
    assert_eq!(r.status, 405);
    srv.shutdown().await;
}

#[tokio::test]
async fn host_header_must_be_loopback() {
    let (srv, _) = spawn(None).await;
    let port = srv.port();
    let evil = format!("evil.example:{port}");
    let r = http(port, "GET", "/api/state", &[("Host", &evil)]).await;
    assert_eq!(r.status, 403, "DNS rebinding host");
    let r = http(port, "GET", "/overlay/streak", &[("Host", &evil)]).await;
    assert_eq!(r.status, 403);
    let lh = format!("localhost:{port}");
    let r = http(port, "GET", "/api/state", &[("Host", &lh)]).await;
    assert_eq!(r.status, 200);
    srv.shutdown().await;
}

#[tokio::test]
async fn token_protects_api_and_ws() {
    let (srv, _) = spawn(Some("s3cret")).await;
    let port = srv.port();
    let json = ("Content-Type", "application/json");
    assert_eq!(post_action(port, "escape", &[json]).await.status, 401);
    assert_eq!(post_action(port, "escape", &[json, ("X-Overlay-Token", "wrong")]).await.status, 401);
    assert_eq!(post_action(port, "escape", &[json, ("X-Overlay-Token", "s3cret")]).await.status, 200);
    assert_eq!(post_action(port, "escape", &[json, ("Authorization", "Bearer s3cret")]).await.status, 200);
    assert_eq!(http(port, "POST", "/api/action/escape?token=s3cret", &[json]).await.status, 200);
    assert_eq!(http(port, "GET", "/api/state", &[]).await.status, 401);
    assert_eq!(ws_status(ws_connect(port, "", None).await.err().unwrap()), 401);
    let mut ws = ws_connect(port, "?token=s3cret", None).await.expect("ws with token");
    assert_eq!(next_state(&mut ws).await["current"], 8);
    // static overlay page stays reachable without token (it passes ?token= on to /ws)
    assert_eq!(http(port, "GET", "/overlay/streak", &[]).await.status, 200);
    srv.shutdown().await;
}

#[tokio::test]
async fn serves_embedded_pages_and_state() {
    let (srv, _) = spawn(None).await;
    let port = srv.port();
    let r = http(port, "GET", "/overlay/streak", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/html"));
    assert!(r.headers.contains("content-security-policy"));
    assert!(r.body.contains("Streak"));
    let r = http(port, "GET", "/assets/overlay-streak/streak.js", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/javascript"));
    let r = http(port, "GET", "/overlay/killer-streak", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/html"));
    assert!(r.body.contains("killer-streak.js"));
    let r = http(port, "GET", "/assets/overlay-killer-streak/killer-streak.js", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/javascript"));
    let r = http(port, "GET", "/assets/overlay-killer-streak/killer-streak.css", &[]).await;
    assert_eq!(r.status, 200);
    let r = http(port, "GET", "/overlay/duel", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/html"));
    assert!(r.body.contains("duel.js"));
    let r = http(port, "GET", "/assets/overlay-duel/duel.js", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: text/javascript"));
    let r = http(port, "GET", "/assets/overlay-duel/duel.css", &[]).await;
    assert_eq!(r.status, 200);
    let r = http(port, "GET", "/overlay/randomizer", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.body.contains("randomizer.js"));
    for file in ["randomizer.js", "randomizer.css"] {
        let r = http(port, "GET", &format!("/assets/overlay-randomizer/{file}"), &[]).await;
        assert_eq!(r.status, 200, "{file}");
    }
    let r = http(port, "GET", "/assets/killers/the-nurse.webp", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.headers.contains("content-type: image/webp"));
    assert!(server::web_asset("killers/small/the-nurse.webp").is_some());
    assert!(server::web_asset("../Cargo.toml").is_none());
    let r = http(port, "GET", "/assets/tokens.css", &[]).await;
    assert_eq!(r.status, 200);
    assert!(r.body.contains("--color-accent: #00FBFF;"));
    let r = http(port, "GET", "/assets/../Cargo.toml", &[]).await;
    assert_ne!(r.status, 200);
    let r = http(port, "GET", "/overlay/does-not-exist", &[]).await;
    assert_eq!(r.status, 404);
    let r = http(port, "GET", "/api/state", &[]).await;
    assert_eq!(r.status, 200);
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["escapes"], 11);
    srv.shutdown().await;
}

#[tokio::test]
async fn port_in_use_error_and_search() {
    let blocker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let busy = blocker.local_addr().unwrap().port();
    let (_tx, rx) = watch::channel(Streak::default());
    let handler: server::ActionHandler = Arc::new(|_: &str| ActionResult::Accepted);

    let err = server::start(ServerConfig { port: busy, port_search: 0, token: None }, rx.clone(), handler.clone())
        .await
        .expect_err("port is busy");
    assert!(matches!(err, server::ServerError::PortInUse { port, .. } if port == busy), "{err}");
    println!("error message: {err}");

    let srv = server::start(ServerConfig { port: busy, port_search: 20, token: None }, rx, handler)
        .await
        .expect("finds a free port");
    assert!(srv.port() > busy && srv.port() <= busy + 20);
    srv.shutdown().await;
}

#[tokio::test]
async fn shutdown_closes_websockets() {
    let (srv, _) = spawn(None).await;
    let mut ws = ws_connect(srv.port(), "", None).await.unwrap();
    next_state(&mut ws).await;
    tokio::time::timeout(Duration::from_secs(5), srv.shutdown()).await.expect("shutdown must not hang");
    // the client sees the close
    let end = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(tungstenite::Message::Close(_))) => break,
                _ => {}
            }
        }
    })
    .await;
    assert!(end.is_ok());
}
