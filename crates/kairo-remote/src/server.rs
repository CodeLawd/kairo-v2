//! The HTTPS and WSS server.

use crate::advertise::Advertiser;
use crate::trust::{self, Client, File};
use crate::{Action, BoxFuture, Identity, LAYERS, Outcome, OutcomeKind, RemoteBackend};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpListener;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role};

/// How long a pairing window stays open.
pub const PAIRING_WINDOW: Duration = Duration::from_secs(120);
/// How long a pair request waits for Allow or Deny.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(60);
/// How often connected clients' state is checked for changes: at most 20
/// snapshots a second.
const STATE_TICK: Duration = Duration::from_millis(50);
const PING_EVERY: Duration = Duration::from_secs(5);
/// The WebSocket's first message, the token, must come this soon.
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: usize = 16 * 1024;
/// The close code for a bad or revoked token.
const UNAUTHORIZED: u16 = 4401;

/// How the server runs.
#[derive(Clone, Debug)]
pub struct Config {
    /// The machine's name, shown in Companion and in `/v1/info`.
    pub name: String,
    /// Kairo's version.
    pub version: String,
    /// `0` picks a free port (tests).
    pub port: u16,
    /// `remote.json`.
    pub file: PathBuf,
    /// Advertise over mDNS.
    pub advertise: bool,
    /// An action that takes longer replies `failed`; stays under
    /// Companion's 5 s action limit.
    pub action_timeout: Duration,
}

/// A paired client, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientInfo {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub paired_at: u64,
    /// A WebSocket from it is open now.
    pub connected: bool,
}

/// The pairing window, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingView {
    Closed,
    Open {
        seconds_left: u64,
    },
    /// A client asks; the operator answers with [`Server::answer`].
    Asking {
        name: String,
        ip: String,
    },
}

enum Pairing {
    Closed,
    Open {
        until: Instant,
    },
    Asking {
        until: Instant,
        name: String,
        ip: String,
        reply: oneshot::Sender<bool>,
    },
}

struct Inner {
    config: Config,
    backend: Arc<dyn RemoteBackend>,
    fingerprint: String,
    file: Mutex<File>,
    pairing: Mutex<Pairing>,
    /// Open WebSockets per client id.
    connected: Mutex<HashMap<String, usize>>,
    /// Bumped on any change Settings shows: pairing, clients, connections.
    changed: watch::Sender<u64>,
    /// The latest snapshot, while anyone is subscribed.
    state: watch::Sender<Arc<Value>>,
    /// The server was dropped: connections still open refuse everything.
    closed: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Inner {
    fn bump(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    fn client_for(&self, token: &str) -> Option<String> {
        let hash = trust::hash(token);
        lock(&self.file)
            .clients
            .iter()
            .find(|c| c.token_hash == hash)
            .map(|c| c.id.clone())
    }

    fn is_trusted(&self, id: &str) -> bool {
        lock(&self.file).clients.iter().any(|c| c.id == id)
    }

    fn authorized(&self, req: &Request<Incoming>) -> Option<String> {
        let value = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
        self.client_for(value.strip_prefix("Bearer ")?)
    }

    fn save(&self, file: &File) {
        if let Err(error) = trust::save(&self.config.file, file) {
            tracing::error!(%error, "[Remote] could not save remote.json");
        }
    }

    /// Lazily closes an expired window.
    fn pairing_view(&self) -> PairingView {
        let mut pairing = lock(&self.pairing);
        let now = Instant::now();
        match &*pairing {
            Pairing::Open { until } if *until <= now => {
                *pairing = Pairing::Closed;
                PairingView::Closed
            }
            Pairing::Open { until } => PairingView::Open {
                seconds_left: until.duration_since(now).as_secs() + 1,
            },
            Pairing::Asking { name, ip, .. } => PairingView::Asking {
                name: name.clone(),
                ip: ip.clone(),
            },
            Pairing::Closed => PairingView::Closed,
        }
    }
}

/// A running server. Dropping it stops listening and advertising, and closes
/// every connection.
pub struct Server {
    inner: Arc<Inner>,
    addr: SocketAddr,
    tasks: Vec<JoinHandle<()>>,
    _advertiser: Option<Advertiser>,
}

impl Drop for Server {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        // Connections outlive the accept loop: refuse on them, and wake every
        // WebSocket so it sees the server is gone.
        self.inner.closed.store(true, Ordering::Release);
        self.inner.bump();
    }
}

impl Server {
    /// Binds and starts serving on the current Tokio runtime.
    pub async fn start(
        config: Config,
        identity: &Identity,
        backend: Arc<dyn RemoteBackend>,
    ) -> Result<Self, String> {
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert.clone().into()],
            rustls::pki_types::PrivateKeyDer::Pkcs8(identity.key.clone().into()),
        )
        .map_err(|e| e.to_string())?;
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let listener = TcpListener::bind(("0.0.0.0", config.port))
            .await
            .map_err(|e| format!("Port {} is unavailable: {e}", config.port))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let advertiser = if config.advertise {
            match Advertiser::start(&config.name, addr.port()) {
                Ok(a) => Some(a),
                Err(error) => {
                    // Manual host and port still work.
                    tracing::warn!(%error, "[Remote] mDNS advertising failed");
                    None
                }
            }
        } else {
            None
        };
        let file = trust::load(&config.file);
        let inner = Arc::new(Inner {
            fingerprint: identity.fingerprint(),
            config,
            backend,
            file: Mutex::new(file),
            pairing: Mutex::new(Pairing::Closed),
            connected: Mutex::default(),
            changed: watch::channel(0).0,
            state: watch::channel(Arc::new(Value::Null)).0,
            closed: AtomicBool::new(false),
        });
        let accept = tokio::spawn(accept_loop(listener, acceptor, inner.clone()));
        let poll = tokio::spawn(poll_state(inner.clone()));
        tracing::info!(%addr, "[Remote] listening");
        Ok(Self {
            inner,
            addr,
            tasks: vec![accept, poll],
            _advertiser: advertiser,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn fingerprint(&self) -> &str {
        &self.inner.fingerprint
    }

    /// Bumps whenever pairing, clients or connections change.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.inner.changed.subscribe()
    }

    /// Opens (or restarts) the pairing window.
    pub fn open_pairing(&self) {
        let mut pairing = lock(&self.inner.pairing);
        let until = Instant::now() + PAIRING_WINDOW;
        match &mut *pairing {
            Pairing::Asking { until: u, .. } => *u = until,
            other => *other = Pairing::Open { until },
        }
        drop(pairing);
        self.inner.bump();
    }

    /// Closes the window; a pending request is denied.
    pub fn close_pairing(&self) {
        *lock(&self.inner.pairing) = Pairing::Closed;
        self.inner.bump();
    }

    pub fn pairing(&self) -> PairingView {
        self.inner.pairing_view()
    }

    /// Allows or denies the client asking now.
    pub fn answer(&self, allow: bool) {
        let mut pairing = lock(&self.inner.pairing);
        if let Pairing::Asking { until, .. } = &*pairing {
            let until = *until;
            if let Pairing::Asking { reply, .. } =
                std::mem::replace(&mut *pairing, Pairing::Open { until })
            {
                let _ = reply.send(allow);
            }
        }
    }

    pub fn clients(&self) -> Vec<ClientInfo> {
        let connected = lock(&self.inner.connected).clone();
        lock(&self.inner.file)
            .clients
            .iter()
            .map(|c| ClientInfo {
                id: c.id.clone(),
                name: c.name.clone(),
                ip: c.ip.clone(),
                paired_at: c.paired_at,
                connected: connected.get(&c.id).is_some_and(|n| *n > 0),
            })
            .collect()
    }

    /// Forgets a client; its open WebSockets close at once.
    pub fn revoke(&self, id: &str) {
        let mut file = lock(&self.inner.file);
        file.clients.retain(|c| c.id != id);
        self.inner.save(&file);
        drop(file);
        self.inner.bump();
    }
}

async fn accept_loop(listener: TcpListener, acceptor: TlsAcceptor, inner: Arc<Inner>) {
    loop {
        let (tcp, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(%error, "[Remote] accept failed");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let inner = inner.clone();
        tokio::spawn(async move {
            let Ok(tls) = acceptor.accept(tcp).await else {
                return;
            };
            let service = hyper::service::service_fn(move |req| {
                let inner = inner.clone();
                async move { Ok::<_, hyper::Error>(route(inner, req, peer.ip()).await) }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(tls), service)
                .with_upgrades()
                .await;
        });
    }
}

type Reply = Response<Full<Bytes>>;

fn reply(status: StatusCode, body: Value) -> Reply {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn error(status: StatusCode, message: &str) -> Reply {
    reply(status, json!({ "error": message }))
}

async fn body_json(req: Request<Incoming>) -> Option<Value> {
    let bytes = Limited::new(req.into_body(), MAX_BODY)
        .collect()
        .await
        .ok()?
        .to_bytes();
    if bytes.is_empty() {
        return Some(json!({}));
    }
    serde_json::from_slice(&bytes).ok()
}

async fn route(inner: Arc<Inner>, req: Request<Incoming>, ip: IpAddr) -> Reply {
    if inner.closed.load(Ordering::Acquire) {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Remote control is off in Kairo",
        );
    }
    let path = req.uri().path().to_owned();
    match (req.method(), path.as_str()) {
        (&Method::GET, "/v1/info") => reply(
            StatusCode::OK,
            json!({
                "name": inner.config.name,
                "version": inner.config.version,
                "apiVersion": crate::API_VERSION,
                "pairing": !matches!(inner.pairing_view(), PairingView::Closed),
                "fingerprint": inner.fingerprint,
            }),
        ),
        (&Method::POST, "/v1/pair") => pair(inner, req, ip).await,
        (&Method::GET, "/v1/state") => upgrade(inner, req),
        (&Method::POST, p) if p.starts_with("/v1/actions/") => {
            let name = p["/v1/actions/".len()..].to_owned();
            act(inner, req, &name).await
        }
        _ => error(StatusCode::NOT_FOUND, "Not found"),
    }
}

/// Resets an unanswered prompt when the request goes away (the client hung
/// up, or the prompt timed out).
struct PromptGuard<'a>(&'a Inner);

impl Drop for PromptGuard<'_> {
    fn drop(&mut self) {
        let mut pairing = lock(&self.0.pairing);
        if let Pairing::Asking { until, .. } = &*pairing {
            *pairing = Pairing::Open { until: *until };
            drop(pairing);
            self.0.bump();
        }
    }
}

async fn pair(inner: Arc<Inner>, req: Request<Incoming>, ip: IpAddr) -> Reply {
    let Some(body) = body_json(req).await else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "Expected JSON");
    };
    let name: String = body
        .get("clientName")
        .and_then(Value::as_str)
        .unwrap_or("Companion")
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    let ip = ip.to_canonical().to_string();
    let (tx, rx) = oneshot::channel();
    {
        let view = inner.pairing_view();
        let mut pairing = lock(&inner.pairing);
        match (&*pairing, view) {
            (Pairing::Asking { .. }, _) => {
                return error(StatusCode::TOO_MANY_REQUESTS, "Another device is asking");
            }
            (Pairing::Open { until }, PairingView::Open { .. }) => {
                *pairing = Pairing::Asking {
                    until: *until,
                    name: name.clone(),
                    ip: ip.clone(),
                    reply: tx,
                };
            }
            _ => return error(StatusCode::FORBIDDEN, "Open pairing in Kairo"),
        }
    }
    inner.bump();
    let guard = PromptGuard(&inner);
    let allowed = matches!(tokio::time::timeout(PROMPT_TIMEOUT, rx).await, Ok(Ok(true)));
    drop(guard);
    if !allowed {
        return error(StatusCode::FORBIDDEN, "Kairo did not allow this device");
    }
    let (Some(token), Some(id)) = (trust::random_token(32), trust::random_token(8)) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "No randomness");
    };
    {
        let mut file = lock(&inner.file);
        file.clients.push(Client {
            id,
            name,
            ip,
            token_hash: trust::hash(&token),
            paired_at: now_ms(),
        });
        inner.save(&file);
    }
    // One Allow closes the window.
    *lock(&inner.pairing) = Pairing::Closed;
    inner.bump();
    reply(
        StatusCode::OK,
        json!({ "token": token, "fingerprint": inner.fingerprint }),
    )
}

fn parse_action(name: &str, body: &Value) -> Result<Action, &'static str> {
    match name {
        "clear_layer" => {
            let layer = body.get("layer").and_then(Value::as_str).unwrap_or("");
            if LAYERS.contains(&layer) {
                Ok(Action::ClearLayer(layer.to_owned()))
            } else {
                Err("Unknown layer")
            }
        }
        "clear_all" => Ok(Action::ClearAll),
        "next" => Ok(Action::Step(1)),
        "previous" => Ok(Action::Step(-1)),
        "media_pause" => Ok(Action::MediaPause(Some(true))),
        "media_resume" => Ok(Action::MediaPause(Some(false))),
        "media_toggle" => Ok(Action::MediaPause(None)),
        "set_look" => {
            let text = |key| {
                body.get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            };
            let look = text("look").ok_or("Choose a look")?;
            Ok(Action::SetLook {
                look: look.to_owned(),
                screen: text("screen").map(str::to_owned),
            })
        }
        _ => Err("Unknown action"),
    }
}

async fn act(inner: Arc<Inner>, req: Request<Incoming>, name: &str) -> Reply {
    if inner.authorized(&req).is_none() {
        return error(StatusCode::UNAUTHORIZED, "Pair again in Kairo");
    }
    let Some(body) = body_json(req).await else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "Expected JSON");
    };
    let action = match parse_action(name, &body) {
        Ok(action) => action,
        Err("Unknown action") => return error(StatusCode::NOT_FOUND, "Unknown action"),
        Err(message) => return error(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let future: BoxFuture<Outcome> = inner.backend.act(action);
    let outcome = tokio::time::timeout(inner.config.action_timeout, future)
        .await
        .unwrap_or_else(|_| Outcome::failed("Kairo is busy"));
    let status = if outcome.outcome == OutcomeKind::Failed {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    reply(status, serde_json::to_value(&outcome).unwrap_or_default())
}

fn upgrade(inner: Arc<Inner>, mut req: Request<Incoming>) -> Reply {
    let is_ws = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let Some(key) = req.headers().get(header::SEC_WEBSOCKET_KEY).cloned() else {
        return error(StatusCode::BAD_REQUEST, "Expected a WebSocket");
    };
    if !is_ws {
        return error(StatusCode::BAD_REQUEST, "Expected a WebSocket");
    }
    let upgrade = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        match upgrade.await {
            Ok(upgraded) => {
                let ws =
                    WebSocketStream::from_raw_socket(TokioIo::new(upgraded), Role::Server, None)
                        .await;
                stream(inner, ws).await;
            }
            Err(error) => tracing::debug!(%error, "[Remote] upgrade failed"),
        }
    });
    let mut response = Response::new(Full::new(Bytes::new()));
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let headers = response.headers_mut();
    headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    if let Ok(accept) = HeaderValue::from_str(&derive_accept_key(key.as_bytes())) {
        headers.insert(header::SEC_WEBSOCKET_ACCEPT, accept);
    }
    response
}

fn close(code: u16, reason: &str) -> Message {
    Message::Close(Some(CloseFrame {
        code: CloseCode::from(code),
        reason: reason.to_owned().into(),
    }))
}

fn state_message(state: &Value) -> Message {
    Message::text(json!({ "type": "state", "state": state }).to_string())
}

/// Counts an open WebSocket for Settings while it lives.
struct Connection<'a> {
    inner: &'a Inner,
    id: String,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        let mut connected = lock(&self.inner.connected);
        if let Some(n) = connected.get_mut(&self.id) {
            *n = n.saturating_sub(1);
        }
        drop(connected);
        self.inner.bump();
    }
}

async fn stream<S>(inner: Arc<Inner>, mut ws: WebSocketStream<S>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    // The token comes first, never in the URL.
    let first = tokio::time::timeout(AUTH_TIMEOUT, ws.next()).await;
    let token = match first {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("token").and_then(Value::as_str).map(str::to_owned)),
        _ => None,
    };
    let Some(id) = token.as_deref().and_then(|t| inner.client_for(t)) else {
        let _ = ws.send(close(UNAUTHORIZED, "Pair again in Kairo")).await;
        return;
    };
    *lock(&inner.connected).entry(id.clone()).or_default() += 1;
    inner.bump();
    let _connection = Connection {
        inner: &inner,
        id: id.clone(),
    };

    let mut state = inner.state.subscribe();
    let mut changed = inner.changed.subscribe();
    // A fresh read, not the cached one: it may be stale or still empty.
    let snapshot = Arc::new(inner.backend.state());
    inner.state.send_replace(snapshot.clone());
    state.mark_unchanged();
    if ws.send(state_message(&snapshot)).await.is_err() {
        return;
    }
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    loop {
        tokio::select! {
            result = state.changed() => {
                if result.is_err() {
                    return;
                }
                let snapshot = state.borrow_and_update().clone();
                if ws.send(state_message(&snapshot)).await.is_err() {
                    return;
                }
            }
            result = changed.changed() => {
                if result.is_err() || inner.closed.load(Ordering::Acquire) || !inner.is_trusted(&id) {
                    let _ = ws.send(close(UNAUTHORIZED, "Pair again in Kairo")).await;
                    return;
                }
            }
            _ = ping.tick() => {
                if ws.send(Message::Ping(Bytes::new())).await.is_err() {
                    return;
                }
            }
            message = ws.next() => match message {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

/// Reads the snapshot while anyone listens, and publishes it when it changed.
async fn poll_state(inner: Arc<Inner>) {
    let mut tick = tokio::time::interval(STATE_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        if inner.state.receiver_count() == 0 {
            continue;
        }
        let snapshot = inner.backend.state();
        if *inner.state.borrow().as_ref() != snapshot {
            inner.state.send_replace(Arc::new(snapshot));
        }
    }
}
