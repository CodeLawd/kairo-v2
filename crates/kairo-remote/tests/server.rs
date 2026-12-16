//! The remote-control server end to end, over real TLS, against a fake
//! backend: info, pairing, actions, the state stream and revocation.

use futures_util::{SinkExt, StreamExt};
use kairo_remote::{
    Action, BoxFuture, Config, Identity, Outcome, PairingView, RemoteBackend, Server,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Fake {
    state: Mutex<Value>,
    actions: Mutex<Vec<Action>>,
    hang: Mutex<bool>,
}

impl RemoteBackend for Fake {
    fn state(&self) -> Value {
        self.state.lock().unwrap().clone()
    }
    fn act(&self, action: Action) -> BoxFuture<Outcome> {
        self.actions.lock().unwrap().push(action);
        let hang = *self.hang.lock().unwrap();
        Box::pin(async move {
            if hang {
                std::future::pending::<()>().await;
            }
            Outcome::applied()
        })
    }
}

/// Accepts any certificate: the tests check the pin themselves, as the
/// Companion module does.
#[derive(Debug)]
struct AnyCert;

impl ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

struct Harness {
    server: Server,
    fake: Arc<Fake>,
    _dir: tempfile::TempDir,
}

async fn start() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let fake = Arc::new(Fake::default());
    *fake.state.lock().unwrap() = json!({ "text": { "onAir": true } });
    let identity = Identity::generate("Test").unwrap();
    let server = Server::start(
        Config {
            name: "Booth Mac".into(),
            version: "9.9.9".into(),
            port: 0,
            file: dir.path().join("remote.json"),
            advertise: false,
            action_timeout: Duration::from_millis(300),
        },
        &identity,
        fake.clone(),
    )
    .await
    .unwrap();
    Harness {
        server,
        fake,
        _dir: dir,
    }
}

async fn connect(h: &Harness) -> TlsStream<TcpStream> {
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(AnyCert))
    .with_no_client_auth();
    let tcp = TcpStream::connect(("127.0.0.1", h.server.local_addr().port()))
        .await
        .unwrap();
    let tls = TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from("kairo.local").unwrap(), tcp)
        .await
        .unwrap();
    // The pin: what the client saw is what the server reports.
    let cert = &tls.get_ref().1.peer_certificates().unwrap()[0];
    let seen = Sha256::digest(cert.as_ref())
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    assert_eq!(seen, h.server.fingerprint());
    tls
}

async fn request(
    h: &Harness,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let mut tls = connect(h).await;
    let body = body.to_string();
    let auth = token.map_or(String::new(), |t| format!("Authorization: Bearer {t}\r\n"));
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: kairo.local\r\nConnection: close\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    tls.write_all(head.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    let _ = tls.read_to_end(&mut out).await;
    let text = String::from_utf8_lossy(&out);
    let status = text[9..12].parse().unwrap();
    let json = text
        .split_once("\r\n\r\n")
        .and_then(|(_, b)| serde_json::from_str(b).ok())
        .unwrap_or(Value::Null);
    (status, json)
}

/// Opens the window, asks to pair, and answers as the operator would.
async fn pair(h: &Harness, allow: bool) -> (u16, Value) {
    h.server.open_pairing();
    let asking = async {
        loop {
            if let PairingView::Asking { name, ip } = h.server.pairing() {
                assert_eq!(name, "Booth Companion");
                assert_eq!(ip, "127.0.0.1");
                h.server.answer(allow);
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let (result, ()) = tokio::join!(
        request(
            h,
            "POST",
            "/v1/pair",
            None,
            json!({ "clientName": "Booth Companion" })
        ),
        asking
    );
    result
}

#[tokio::test(flavor = "multi_thread")]
async fn info_needs_no_token_and_names_the_certificate() {
    let h = start().await;
    let (status, body) = request(&h, "GET", "/v1/info", None, Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(body["name"], "Booth Mac");
    assert_eq!(body["apiVersion"], 1);
    assert_eq!(body["pairing"], false);
    assert_eq!(body["fingerprint"], h.server.fingerprint());
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_needs_the_window_and_allow_then_the_token_acts_until_revoked() {
    let h = start().await;
    // Window closed.
    let (status, _) = request(&h, "POST", "/v1/pair", None, json!({})).await;
    assert_eq!(status, 403);

    // Deny keeps the window open; Allow issues a token and closes it.
    let (status, _) = pair(&h, false).await;
    assert_eq!(status, 403);
    assert!(matches!(h.server.pairing(), PairingView::Open { .. }));
    let (status, body) = pair(&h, true).await;
    assert_eq!(status, 200);
    assert_eq!(body["fingerprint"], h.server.fingerprint());
    let token = body["token"].as_str().unwrap().to_owned();
    assert_eq!(h.server.pairing(), PairingView::Closed);
    let clients = h.server.clients();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].name, "Booth Companion");

    // Actions need the token and reply once applied.
    let clear = json!({ "layer": "slide" });
    let (status, _) = request(&h, "POST", "/v1/actions/clear_layer", None, clear.clone()).await;
    assert_eq!(status, 401);
    let (status, body) = request(
        &h,
        "POST",
        "/v1/actions/clear_layer",
        Some(&token),
        clear.clone(),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["outcome"], "applied");
    assert_eq!(
        *h.fake.actions.lock().unwrap(),
        vec![Action::ClearLayer("slide".into())]
    );
    let (status, _) = request(
        &h,
        "POST",
        "/v1/actions/clear_layer",
        Some(&token),
        json!({ "layer": "everything" }),
    )
    .await;
    assert_eq!(status, 422);
    let (status, _) = request(&h, "POST", "/v1/actions/launch", Some(&token), json!({})).await;
    assert_eq!(status, 404);
    for (name, action) in [
        ("clear_all", Action::ClearAll),
        ("next", Action::Step(1)),
        ("previous", Action::Step(-1)),
        ("media_pause", Action::MediaPause(Some(true))),
        ("media_resume", Action::MediaPause(Some(false))),
        ("media_toggle", Action::MediaPause(None)),
    ] {
        let path = format!("/v1/actions/{name}");
        let (status, _) = request(&h, "POST", &path, Some(&token), json!({})).await;
        assert_eq!(status, 200, "{name}");
        assert_eq!(h.fake.actions.lock().unwrap().last(), Some(&action));
    }

    for (body, screen) in [
        (json!({ "look": "t1" }), None),
        (
            json!({ "look": "t1", "screen": "main" }),
            Some("main".to_owned()),
        ),
    ] {
        let path = "/v1/actions/set_look";
        let (status, _) = request(&h, "POST", path, Some(&token), body).await;
        assert_eq!(status, 200);
        let look = "t1".to_owned();
        assert_eq!(
            h.fake.actions.lock().unwrap().last(),
            Some(&Action::SetLook { look, screen })
        );
    }
    let (status, _) = request(
        &h,
        "POST",
        "/v1/actions/set_look",
        Some(&token),
        json!({ "screen": "main" }),
    )
    .await;
    assert_eq!(status, 422);

    // A slow action fails rather than outliving Companion's limit.
    *h.fake.hang.lock().unwrap() = true;
    let (status, body) = request(
        &h,
        "POST",
        "/v1/actions/clear_layer",
        Some(&token),
        clear.clone(),
    )
    .await;
    assert_eq!(status, 500);
    assert_eq!(body["outcome"], "failed");

    h.server.revoke(&clients[0].id);
    let (status, _) = request(&h, "POST", "/v1/actions/clear_layer", Some(&token), clear).await;
    assert_eq!(status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_request_while_one_is_asking_is_turned_away() {
    let h = start().await;
    h.server.open_pairing();
    let ask = request(
        &h,
        "POST",
        "/v1/pair",
        None,
        json!({ "clientName": "Booth Companion" }),
    );
    let second = async {
        while !matches!(h.server.pairing(), PairingView::Asking { .. }) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let (status, _) = request(&h, "POST", "/v1/pair", None, json!({})).await;
        h.server.answer(false);
        status
    };
    let ((status, _), second) = tokio::join!(ask, second);
    assert_eq!(status, 403);
    assert_eq!(second, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_stream_sends_state_then_changes_and_closes_on_revoke() {
    let h = start().await;
    let (_, body) = pair(&h, true).await;
    let token = body["token"].as_str().unwrap().to_owned();

    // A bad token is closed with 4401.
    let tls = connect(&h).await;
    let (mut ws, _) = tokio_tungstenite::client_async("wss://kairo.local/v1/state", tls)
        .await
        .unwrap();
    ws.send(Message::text(json!({ "token": "nope" }).to_string()))
        .await
        .unwrap();
    match ws.next().await {
        Some(Ok(Message::Close(Some(frame)))) => assert_eq!(u16::from(frame.code), 4401),
        other => panic!("expected a close, got {other:?}"),
    }

    let tls = connect(&h).await;
    let (mut ws, _) = tokio_tungstenite::client_async("wss://kairo.local/v1/state", tls)
        .await
        .unwrap();
    ws.send(Message::text(json!({ "token": token }).to_string()))
        .await
        .unwrap();
    let next_state = |message: Option<Result<Message, _>>| -> Value {
        match message {
            Some(Ok(Message::Text(text))) => {
                let v: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(v["type"], "state");
                v["state"].clone()
            }
            other => panic!("expected state, got {other:?}"),
        }
    };
    assert_eq!(
        next_state(ws.next().await),
        json!({ "text": { "onAir": true } })
    );
    assert!(h.server.clients()[0].connected);

    // A change made in Kairo arrives without asking.
    *h.fake.state.lock().unwrap() = json!({ "text": { "onAir": false } });
    let state = tokio::time::timeout(Duration::from_secs(2), ws.next())
        .await
        .unwrap();
    assert_eq!(next_state(state), json!({ "text": { "onAir": false } }));

    // Revoking closes it at once.
    h.server.revoke(&h.server.clients()[0].id);
    let closed = tokio::time::timeout(Duration::from_secs(2), ws.next())
        .await
        .unwrap();
    match closed {
        Some(Ok(Message::Close(Some(frame)))) => assert_eq!(u16::from(frame.code), 4401),
        other => panic!("expected a close, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_server_keeps_its_paired_clients() {
    let dir = tempfile::tempdir().unwrap();
    let identity = Identity::generate("Test").unwrap();
    let config = Config {
        name: "Booth Mac".into(),
        version: "1".into(),
        port: 0,
        file: dir.path().join("remote.json"),
        advertise: false,
        action_timeout: Duration::from_secs(1),
    };
    let fake = Arc::new(Fake::default());
    let h = Harness {
        server: Server::start(config.clone(), &identity, fake.clone())
            .await
            .unwrap(),
        fake: fake.clone(),
        _dir: tempfile::tempdir().unwrap(),
    };
    let (_, body) = pair(&h, true).await;
    let token = body["token"].as_str().unwrap().to_owned();
    drop(h);

    let h = Harness {
        server: Server::start(config, &identity, fake.clone())
            .await
            .unwrap(),
        fake,
        _dir: dir,
    };
    let (status, _) = request(
        &h,
        "POST",
        "/v1/actions/clear_layer",
        Some(&token),
        json!({ "layer": "slide" }),
    )
    .await;
    assert_eq!(status, 200);
    // The token itself is never stored.
    let file = std::fs::read_to_string(h._dir.path().join("remote.json")).unwrap();
    assert!(!file.contains(&token));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_the_server_closes_open_streams() {
    let h = start().await;
    let (_, body) = pair(&h, true).await;
    let token = body["token"].as_str().unwrap().to_owned();
    let tls = connect(&h).await;
    let (mut ws, _) = tokio_tungstenite::client_async("wss://kairo.local/v1/state", tls)
        .await
        .unwrap();
    ws.send(Message::text(json!({ "token": token }).to_string()))
        .await
        .unwrap();
    assert!(matches!(ws.next().await, Some(Ok(Message::Text(_)))));
    let Harness { server, fake, _dir } = h;
    drop(server);
    let closed = tokio::time::timeout(Duration::from_secs(2), ws.next())
        .await
        .unwrap();
    assert!(
        matches!(closed, Some(Ok(Message::Close(_))) | None | Some(Err(_))),
        "got {closed:?}"
    );
    drop(fake);
}
