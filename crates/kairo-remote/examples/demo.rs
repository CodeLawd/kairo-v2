//! A stand-in Kairo for trying the Companion module without the app: serves
//! the remote API on a port, allows every pairing request, and flips slide
//! text on and off every two seconds.
//!
//! `cargo run -p kairo-remote --example demo -- 47800 [--advertise]`

use kairo_remote::{
    Action, BoxFuture, Config, Identity, Outcome, PairingView, RemoteBackend, Server,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

struct Demo(AtomicBool);

impl RemoteBackend for Demo {
    fn state(&self) -> Value {
        let on = self.0.load(Ordering::Relaxed);
        json!({ "text": { "onAir": on }, "layers": { "slide": on, "background": true } })
    }
    fn act(&self, action: Action) -> BoxFuture<Outcome> {
        println!("action: {action:?}");
        if action == Action::ClearLayer("slide".into()) {
            self.0.store(false, Ordering::Relaxed);
        }
        Box::pin(async { Outcome::applied() })
    }
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let port = args
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(kairo_remote::DEFAULT_PORT);
    let advertise = args.any(|a| a == "--advertise");
    let dir = std::env::temp_dir().join("kairo-remote-demo");
    std::fs::create_dir_all(&dir).unwrap();
    let identity = Identity::generate("Demo").unwrap();
    let backend = Arc::new(Demo(AtomicBool::new(true)));
    let server = Server::start(
        Config {
            name: "Kairo Demo".into(),
            version: "0.0.0".into(),
            port,
            file: dir.join("remote.json"),
            advertise,
            action_timeout: Duration::from_secs(4),
        },
        &identity,
        backend.clone(),
    )
    .await
    .unwrap();
    println!(
        "listening on {} fingerprint {}",
        server.local_addr(),
        server.fingerprint()
    );
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let mut n = 0u32;
    loop {
        tick.tick().await;
        n += 1;
        if !matches!(
            server.pairing(),
            PairingView::Open { .. } | PairingView::Asking { .. }
        ) {
            server.open_pairing();
        }
        if let PairingView::Asking { name, ip } = server.pairing() {
            println!("allowing {name} at {ip}");
            server.answer(true);
        }
        if n.is_multiple_of(10) {
            backend.0.fetch_xor(true, Ordering::Relaxed);
        }
    }
}
