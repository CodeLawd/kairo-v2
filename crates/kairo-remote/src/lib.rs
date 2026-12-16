//! Remote control for show-control surfaces such as Bitfocus Companion.
//!
//! An opt-in HTTPS and WSS server (`plans/006-companion-control.md`):
//!
//! - `GET /v1/info`: who this Kairo is, no auth.
//! - `POST /v1/pair`: asks the operator, while they have opened a pairing
//!   window, to allow a client; returns a token and the certificate
//!   fingerprint the client pins.
//! - `POST /v1/actions/<name>`: runs an action and replies once it is applied
//!   or rejected.
//! - `GET /v1/state`: a WebSocket of whole state snapshots.
//!
//! Every request but `info` and `pair` needs `Authorization: Bearer <token>`
//! (the WebSocket takes it as its first message). Only token hashes are kept.
//! The application implements [`RemoteBackend`]; tests use a fake.

mod advertise;
mod identity;
mod server;
mod trust;

pub use identity::{Identity, IdentityError};
pub use server::{ClientInfo, Config, PairingView, Server};
pub use trust::{Prefs, load_prefs, save_prefs};

use serde::Serialize;
use std::future::Future;
use std::pin::Pin;

/// The API version `/v1/info` reports. Add fields, never rename.
pub const API_VERSION: u32 = 1;

/// The mDNS service type advertised while the server runs.
pub const SERVICE_TYPE: &str = "_kairo-remote._tcp.local.";

/// The port used unless the operator picks another.
pub const DEFAULT_PORT: u16 = 47800;

/// The layers `clear_layer` accepts, as the Operator names them.
pub const LAYERS: [&str; 6] = [
    "audio",
    "messages",
    "props",
    "slide",
    "background",
    "camera",
];

/// A request from a paired client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Takes one layer down; one of [`LAYERS`].
    ClearLayer(String),
    /// Text and background together, then every other lit layer: the
    /// Operator's Clear All.
    ClearAll,
    /// Steps whatever Next would move now (on-air text first, then a live
    /// deck): `1` forward, `-1` back.
    Step(i8),
    /// Pauses (`Some(true)`), resumes (`Some(false)`) or toggles (`None`)
    /// the live video.
    MediaPause(Option<bool>),
    /// Gives a screen (every screen when `None`) the saved theme `look`, as
    /// the Looks popover does. Ids come from the state's `looks`.
    SetLook {
        look: String,
        screen: Option<String>,
    },
}

/// How an action ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeKind {
    Applied,
    AtEnd,
    NothingLive,
    Failed,
}

/// What an action's reply says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub outcome: OutcomeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Outcome {
    pub fn applied() -> Self {
        Self {
            outcome: OutcomeKind::Applied,
            message: None,
        }
    }

    pub fn at_end() -> Self {
        Self {
            outcome: OutcomeKind::AtEnd,
            message: None,
        }
    }

    pub fn nothing_live() -> Self {
        Self {
            outcome: OutcomeKind::NothingLive,
            message: None,
        }
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            outcome: OutcomeKind::Failed,
            message: Some(message.into()),
        }
    }
}

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// The application's side: what is live, and how to act on it.
pub trait RemoteBackend: Send + Sync + 'static {
    /// The whole state snapshot, as sent on `/v1/state`. Called often while a
    /// client is connected, so keep it cheap.
    fn state(&self) -> serde_json::Value;
    /// Runs `action`; resolves once it is applied or rejected.
    fn act(&self, action: Action) -> BoxFuture<Outcome>;
}
