//! Local OBS server (axum + tokio), bound to `127.0.0.1` only.
//!
//! The server owns no application state. It gets
//! * a `tokio::sync::watch::Receiver<S>` with the current state (any `Serialize`),
//!   pushed to every WebSocket client on connect and on every change, and
//! * an [`ActionHandler`] callback for incoming actions (`POST /api/action/{name}`).
//!
//! Endpoints:
//! | Route | |
//! |---|---|
//! | `GET /overlay/{name}` | overlay page (embedded from `web/overlay-{name}/`), e.g. `streak`, `killer-streak`, `duel`, `randomizer` |
//! | `GET /assets/{*path}` | embedded files from `web/` (fonts, js, css, …) |
//! | `GET /assets/tokens.css` | CSS variables generated from `web/tokens.json` |
//! | `GET /ws` | WebSocket: `{"type":"state","data":…}` on connect + on change |
//! | `GET /api/state` | current state as JSON |
//! | `POST /api/action/{name}` | trigger an action (Stream Deck, scripts) |
//!
//! Security: see [`security`] (Host, Origin, POST marker, optional token).

pub mod security;
pub mod tokens;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

pub use security::{ACTION_HEADER, Security, TOKEN_HEADER};

/// Default port (unusual on purpose; configurable).
pub const DEFAULT_PORT: u16 = 47823;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Port to bind on 127.0.0.1. `0` = let the OS choose (tests).
    pub port: u16,
    /// If `port` is taken, try up to this many following ports (0 = fail immediately).
    pub port_search: u16,
    /// If set, `/ws` and `/api/*` require this token.
    pub token: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { port: DEFAULT_PORT, port_search: 10, token: None }
    }
}

/// Result of an action callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionResult {
    Accepted,
    /// Unknown action name -> HTTP 404.
    Unknown,
}

/// Callback for incoming actions (called on a tokio worker thread; keep it short,
/// e.g. forward into a channel of the core).
pub type ActionHandler = Arc<dyn Fn(&str) -> ActionResult + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("port {port} on 127.0.0.1 is already in use (tried up to port {last})")]
    PortInUse { port: u16, last: u16 },
    #[error("could not bind 127.0.0.1:{port}: {source}")]
    Bind { port: u16, source: std::io::Error },
    #[error("could not start server runtime: {0}")]
    Runtime(std::io::Error),
}

#[derive(RustEmbed)]
#[folder = "../../web/"]
struct WebAssets;

/// A file of the embedded `web/` folder (killer portraits, fonts, …), e.g. `killers/the-nurse.webp`.
/// Lets the app draw the same images as the OBS pages without a second copy in the binary.
pub fn web_asset(path: &str) -> Option<std::borrow::Cow<'static, [u8]>> {
    if path.contains("..") || path.contains('\\') {
        return None;
    }
    WebAssets::get(path).map(|f| f.data)
}

struct Ctx<S> {
    state: watch::Receiver<S>,
    on_action: ActionHandler,
    sec: Security,
    shutdown: watch::Receiver<bool>,
}

impl<S> Clone for Ctx<S> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            on_action: self.on_action.clone(),
            sec: self.sec.clone(),
            shutdown: self.shutdown.clone(),
        }
    }
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

/// Running server (inside an existing tokio runtime).
#[derive(Debug)]
pub struct ServerHandle {
    addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl ServerHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
    /// Actually bound port (may differ from the configured one, see `port_search`).
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
    /// `http://127.0.0.1:<port>/overlay/<name>` – the URL for the OBS browser source.
    pub fn overlay_url(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/overlay/{name}", self.port())
    }
    /// Closes WebSockets and stops the server.
    pub async fn shutdown(self) {
        let _ = self.shutdown_tx.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(3), self.task).await;
    }
}

async fn bind(cfg: &ServerConfig) -> Result<TcpListener, ServerError> {
    let tries = if cfg.port == 0 { 0 } else { cfg.port_search };
    let mut last = cfg.port;
    for i in 0..=tries {
        let Some(port) = cfg.port.checked_add(i) else { break };
        last = port;
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            Ok(l) => return Ok(l),
            // AddrInUse; PermissionDenied = port in a Windows excluded range (Hyper-V/WSL)
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                continue;
            }
            Err(e) => return Err(ServerError::Bind { port, source: e }),
        }
    }
    Err(ServerError::PortInUse { port: cfg.port, last })
}

/// Starts the server on the current tokio runtime.
pub async fn start<S>(
    config: ServerConfig,
    state: watch::Receiver<S>,
    on_action: ActionHandler,
) -> Result<ServerHandle, ServerError>
where
    S: Serialize + Send + Sync + 'static,
{
    let listener = bind(&config).await?;
    let addr = listener.local_addr().map_err(|e| ServerError::Bind { port: config.port, source: e })?;
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let ctx = Ctx {
        state,
        on_action,
        sec: Security { port: addr.port(), token: config.token.clone() },
        shutdown: shutdown_rx.clone(),
    };
    let app = router(ctx);
    let mut stop = shutdown_rx;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stop.wait_for(|v| *v).await;
            })
            .await;
    });
    Ok(ServerHandle { addr, shutdown_tx, task })
}

/// Server with its own small tokio runtime – for non-async callers (GPUI app).
/// Dropping it stops the server (do not drop it from inside a tokio runtime).
pub struct BackgroundServer {
    handle: Option<ServerHandle>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl BackgroundServer {
    pub fn start<S>(
        config: ServerConfig,
        state: watch::Receiver<S>,
        on_action: ActionHandler,
    ) -> Result<Self, ServerError>
    where
        S: Serialize + Send + Sync + 'static,
    {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("obs-server")
            .enable_all()
            .build()
            .map_err(ServerError::Runtime)?;
        let handle = runtime.block_on(start(config, state, on_action))?;
        Ok(Self { handle: Some(handle), runtime: Some(runtime) })
    }

    pub fn port(&self) -> u16 {
        self.handle.as_ref().map(|h| h.port()).unwrap_or(0)
    }

    pub fn overlay_url(&self, name: &str) -> String {
        self.handle.as_ref().map(|h| h.overlay_url(name)).unwrap_or_default()
    }
}

impl Drop for BackgroundServer {
    fn drop(&mut self) {
        if let (Some(h), Some(rt)) = (self.handle.take(), self.runtime.take()) {
            rt.block_on(h.shutdown());
            rt.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

fn router<S: Serialize + Send + Sync + 'static>(ctx: Ctx<S>) -> Router {
    let sec = ctx.sec.clone();
    Router::new()
        .route("/overlay/{name}", get(overlay_page::<S>))
        .route("/assets/tokens.css", get(tokens_css))
        .route("/assets/{*path}", get(asset))
        .route("/api/state", get(api_state::<S>))
        .route("/api/action/{name}", post(api_action::<S>))
        .route("/ws", get(ws_upgrade::<S>))
        .fallback(|| async { (StatusCode::NOT_FOUND, "not found") })
        .with_state(ctx)
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let sec = sec.clone();
            async move {
                if let Err(r) = sec.check_host(req.headers()) {
                    return r;
                }
                let mut resp = next.run(req).await;
                let h = resp.headers_mut();
                h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
                h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                resp
            }
        }))
}

fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn embedded(path: &str) -> Response {
    if path.contains("..") || path.contains('\\') {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    match WebAssets::get(path) {
        Some(file) => {
            ([(header::CONTENT_TYPE, mime_for(path))], file.data.into_owned()).into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn overlay_page<S: Send + Sync + 'static>(State(ctx): State<Ctx<S>>, Path(name): Path<String>) -> Response {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let mut resp = embedded(&format!("overlay-{name}/index.html"));
    if resp.status() == StatusCode::OK {
        let port = ctx.sec.port;
        let csp = format!(
            "default-src 'self'; connect-src 'self' ws://127.0.0.1:{port} ws://localhost:{port}; \
             img-src 'self' data:; frame-ancestors 'self'"
        );
        if let Ok(v) = HeaderValue::from_str(&csp) {
            resp.headers_mut().insert(header::CONTENT_SECURITY_POLICY, v);
        }
    }
    resp
}

async fn asset(Path(path): Path<String>) -> Response {
    embedded(&path)
}

async fn tokens_css() -> Response {
    let Some(file) = WebAssets::get("tokens.json") else {
        return (StatusCode::NOT_FOUND, "tokens.json missing").into_response();
    };
    match tokens::css_from_json(&String::from_utf8_lossy(&file.data)) {
        Ok(css) => ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], css).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("tokens.json invalid: {e}")).into_response(),
    }
}

fn state_json<S: Serialize>(rx: &watch::Receiver<S>) -> serde_json::Value {
    serde_json::to_value(&*rx.borrow()).unwrap_or(serde_json::Value::Null)
}

fn envelope<S: Serialize>(state: &S) -> String {
    serde_json::json!({ "type": "state", "data": state }).to_string()
}

async fn api_state<S: Serialize + Send + Sync + 'static>(
    State(ctx): State<Ctx<S>>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Response {
    if let Err(r) = ctx.sec.check_origin(&headers).and_then(|_| ctx.sec.check_token(&headers, q.token.as_deref())) {
        return r;
    }
    axum::Json(state_json(&ctx.state)).into_response()
}

async fn api_action<S: Serialize + Send + Sync + 'static>(
    State(ctx): State<Ctx<S>>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
) -> Response {
    let checks = ctx
        .sec
        .check_origin(&headers)
        .and_then(|_| ctx.sec.check_post_marker(&headers))
        .and_then(|_| ctx.sec.check_token(&headers, q.token.as_deref()));
    if let Err(r) = checks {
        return r;
    }
    match (ctx.on_action)(&name) {
        ActionResult::Accepted => {
            axum::Json(serde_json::json!({ "ok": true, "action": name })).into_response()
        }
        ActionResult::Unknown => (
            StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({ "ok": false, "error": "unknown action", "action": name })),
        )
            .into_response(),
    }
}

async fn ws_upgrade<S: Serialize + Send + Sync + 'static>(
    State(ctx): State<Ctx<S>>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(r) = ctx.sec.check_origin(&headers).and_then(|_| ctx.sec.check_token(&headers, q.token.as_deref())) {
        return r;
    }
    ws.on_upgrade(move |socket| ws_session(socket, ctx.state, ctx.shutdown))
}

async fn ws_session<S: Serialize + Send + Sync + 'static>(
    mut socket: WebSocket,
    mut state: watch::Receiver<S>,
    mut shutdown: watch::Receiver<bool>,
) {
    let first = envelope(&*state.borrow_and_update());
    if socket.send(Message::Text(first.into())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            changed = state.changed() => {
                if changed.is_err() {
                    break; // state sender dropped
                }
                let text = envelope(&*state.borrow_and_update());
                if socket.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {} // pings are answered by axum; client messages are ignored for now
            },
            _ = async { let _ = shutdown.wait_for(|v| *v).await; } => {
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
        }
    }
}
