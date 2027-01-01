//! Companion Control: the remote-control server over the application's
//! services (`plans/006-companion-control.md`). Off until the operator turns
//! it on in Settings › Remote Control; on again at launch once they have.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use kairo_domain::overlay_outputs::is_rendered_kind;
use kairo_domain::settings::AppSettings;
use kairo_remote::{Action, BoxFuture, Config, Identity, Outcome, Prefs, RemoteBackend, Server};
use kairo_store::secrets::SecureStore;
use serde_json::{Value, json};
use ui_operator::layers::Layer;
use ui_settings::{CompanionClient, CompanionPairing, CompanionStatus};
use ui_theme::backend::{Listening, ThemeBackend, ThemeFeed};
use ui_theme::ops::Op;

use crate::services::ApplicationServices;
use crate::theme::ServicesTheme;

/// The secure-store slot for the certificate and its key.
const IDENTITY_SLOT: &str = "remote-identity";
/// Under Companion's 5 s action limit.
const ACTION_TIMEOUT: Duration = Duration::from_secs(4);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What is live, read from the services: cheap enough to poll.
struct LiveBackend {
    services: Arc<ApplicationServices>,
    theme: Arc<ServicesTheme>,
    /// [`looks`] of the latest settings: parsing them on every poll is too slow.
    looks: Arc<Mutex<Value>>,
    _listening: Mutex<Listening>,
}

/// The saved themes, the screens, and which theme each screen uses.
fn looks(settings: &AppSettings) -> Value {
    let screens: Vec<Value> = settings
        .overlay
        .outputs
        .iter()
        .filter(|o| is_rendered_kind(o.kind))
        .map(|o| {
            json!({
                "id": o.id,
                "name": o.name,
                "scripture": o.theme_id,
                "lyrics": o.lyrics.as_ref().and_then(|l| l.theme_id.as_ref()),
            })
        })
        .collect();
    let items: Vec<Value> = settings
        .theme_library
        .iter()
        .map(|t| json!({ "id": t.id, "name": t.name, "kind": t.kind }))
        .collect();
    json!({ "items": items, "screens": screens })
}

/// Gives `screen`, or every screen, the theme `look`, and redraws what is on air.
async fn set_look(
    services: &ApplicationServices,
    theme: &ServicesTheme,
    look: String,
    screen: Option<String>,
) -> Outcome {
    let screens = match screen {
        Some(id) => vec![id],
        None => theme
            .snapshot()
            .overlay
            .outputs
            .into_iter()
            .filter(|o| is_rendered_kind(o.kind))
            .map(|o| o.id)
            .collect(),
    };
    if screens.is_empty() {
        return Outcome::failed("Kairo has no screens");
    }
    let mut outcome = Outcome::applied();
    for output_id in screens {
        let (tx, rx) = tokio::sync::oneshot::channel();
        theme.edit(
            Op::Assign {
                theme_id: look.clone(),
                output_id,
            },
            Box::new(move |result| {
                let _ = tx.send(result);
            }),
        );
        match rx.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => outcome = Outcome::failed(error),
            Err(_) => outcome = Outcome::failed("The write was dropped"),
        }
    }
    services.orchestrator.retheme().await;
    outcome
}

impl LiveBackend {
    fn new(services: Arc<ApplicationServices>) -> Self {
        let theme = Arc::new(ServicesTheme::new(services.clone()));
        let cached = Arc::new(Mutex::new(Value::Null));
        let sink = cached.clone();
        // Listen before reading, so no change falls between the two.
        let listening = theme.listen(Arc::new(move |feed| {
            let ThemeFeed::Settings(settings) = feed;
            *lock(&sink) = looks(&settings);
        }));
        let now = looks(&theme.snapshot());
        {
            let mut cached = lock(&cached);
            if cached.is_null() {
                *cached = now;
            }
        }
        Self {
            services,
            theme,
            looks: cached,
            _listening: Mutex::new(listening),
        }
    }

    fn layers(services: &ApplicationServices) -> Vec<(Layer, bool)> {
        let program = services.program.state();
        let track_live = lock(&services.tracks).live_id().is_some();
        let media_live = lock(&services.media).live_item().is_some();
        let engine = &services.engine;
        let document_live = engine
            .surfaces()
            .iter()
            .any(|id| engine.surface_state(id).is_some_and(|s| s.document_mode));
        // `Layer::is_on`, without building a whole `LiveSnapshot`.
        Layer::ALL
            .into_iter()
            .map(|layer| {
                let on = match layer {
                    Layer::Audio => track_live,
                    Layer::Messages => program.message.is_some(),
                    Layer::Props => !program.active_prop_ids.is_empty() || program.logo,
                    Layer::Slide => program.current.is_some(),
                    Layer::Background => media_live || document_live,
                    Layer::Camera => program.camera.is_some(),
                    Layer::Engage => ui_operator::layers::engage_on(&program),
                    Layer::Web => program.web.is_some(),
                };
                (layer, on)
            })
            .collect()
    }
}

impl RemoteBackend for LiveBackend {
    fn state(&self) -> Value {
        let services = &self.services;
        let layers = Self::layers(services);
        let text_on_air = layers.iter().any(|(l, on)| *l == Layer::Slide && *on);
        let program = services.program.state();
        let page = crate::navigation::live_page();
        let source = crate::navigation::program_source(&services.program, page.is_some());
        let (media_live, media_paused) = {
            let media = lock(&services.media);
            (media.live_item().is_some(), media.live_paused())
        };
        let layers: serde_json::Map<String, Value> = layers
            .into_iter()
            .map(|(layer, on)| (layer.id().to_owned(), Value::Bool(on)))
            .collect();
        json!({
            "text": {
                "onAir": text_on_air,
                "reference": program.current.as_ref().map(|c| c.reference.clone()),
            },
            "navigation": { "source": source.id() },
            "document": page.map(|(page, count)| json!({ "page": page + 1, "count": count })),
            "media": { "live": media_live, "paused": media_live && media_paused },
            "layers": layers,
            "looks": lock(&self.looks).clone(),
        })
    }

    fn act(&self, action: Action) -> BoxFuture<Outcome> {
        let services = self.services.clone();
        let theme = self.theme.clone();
        Box::pin(async move {
            match action {
                Action::ClearLayer(id) => {
                    let Some(layer) = Layer::ALL.into_iter().find(|l| l.id() == id) else {
                        return Outcome::failed("Unknown layer");
                    };
                    match crate::operator::clear(&services, layer).await {
                        Ok(()) => Outcome::applied(),
                        Err(error) => Outcome::failed(error),
                    }
                }
                Action::ClearAll => {
                    // As the operator's Clear All: text and background
                    // together, then every other lit layer.
                    let others: Vec<Layer> = LiveBackend::layers(&services)
                        .into_iter()
                        .filter(|(l, on)| *on && !matches!(l, Layer::Slide | Layer::Background))
                        .map(|(l, _)| l)
                        .collect();
                    services.orchestrator.clear_overlay().await;
                    let mut outcome = Outcome::applied();
                    for layer in others {
                        if let Err(error) = crate::operator::clear(&services, layer).await {
                            outcome = Outcome::failed(error);
                        }
                    }
                    outcome
                }
                Action::Step(delta) => crate::navigation::request(delta).await,
                Action::SetLook { look, screen } => set_look(&services, &theme, look, screen).await,
                Action::MediaPause(paused) => {
                    let (live, now) = {
                        let media = lock(&services.media);
                        (media.live_item().is_some(), media.live_paused())
                    };
                    if !live {
                        return Outcome::nothing_live();
                    }
                    services.actions().set_media_paused(paused.unwrap_or(!now));
                    Outcome::applied()
                }
            }
        })
    }
}

/// The server, if on, and the operator's choices.
pub struct RemoteControl {
    services: Arc<ApplicationServices>,
    file: PathBuf,
    server: Mutex<Option<Server>>,
    error: Mutex<Option<String>>,
    /// Told whenever Settings should re-read [`RemoteControl::status`].
    on_change: Box<dyn Fn() + Send + Sync>,
}

/// The machine's name as people know it, without `.local`.
fn machine_name() -> String {
    sysinfo::System::host_name()
        .map(|n| n.trim_end_matches(".local").to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Kairo".to_owned())
}

impl RemoteControl {
    /// Starts the server when the operator left it on.
    pub fn new(
        services: Arc<ApplicationServices>,
        on_change: impl Fn() + Send + Sync + 'static,
    ) -> Arc<Self> {
        let file = services.user_data().join("remote.json");
        let this = Arc::new(Self {
            services,
            file,
            server: Mutex::new(None),
            error: Mutex::new(None),
            on_change: Box::new(on_change),
        });
        let prefs = kairo_remote::load_prefs(&this.file);
        if prefs.enabled {
            let this = this.clone();
            this.services.clone().spawn(async move {
                this.start(prefs.port).await;
            });
        }
        this
    }

    fn secrets(&self) -> SecureStore<'_> {
        SecureStore::new(
            self.services.user_data(),
            self.services.protector.as_ref(),
            "Kairo",
        )
    }

    /// The saved identity, or a new one saved for next time. Without the
    /// secure store it lives only until quit, and clients must pair again.
    fn identity(&self, name: &str) -> Result<Identity, String> {
        let secrets = self.secrets();
        if let Some(identity) = secrets
            .read(IDENTITY_SLOT)
            .and_then(|t| Identity::decode(&t))
        {
            return Ok(identity);
        }
        let identity = Identity::generate(name).map_err(|e| e.to_string())?;
        if !secrets.write(IDENTITY_SLOT, &identity.encode()) {
            tracing::warn!("[Remote] identity not saved; Companion must pair again after quitting");
        }
        Ok(identity)
    }

    async fn start(self: &Arc<Self>, port: u16) {
        let name = machine_name();
        let result = match self.identity(&name) {
            Ok(identity) => {
                let config = Config {
                    name,
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    port,
                    file: self.file.clone(),
                    advertise: true,
                    action_timeout: ACTION_TIMEOUT,
                };
                let backend = Arc::new(LiveBackend::new(self.services.clone()));
                Server::start(config, &identity, backend).await
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(server) => {
                let mut changes = server.changes();
                let this = Arc::downgrade(self);
                self.services.spawn(async move {
                    while changes.changed().await.is_ok() {
                        let Some(this) = this.upgrade() else { break };
                        (this.on_change)();
                    }
                });
                *lock(&self.server) = Some(server);
                *lock(&self.error) = None;
            }
            Err(error) => {
                tracing::error!(%error, "[Remote] could not start");
                *lock(&self.error) = Some(error);
            }
        }
        (self.on_change)();
    }

    /// Turns Companion Control on or off, on `port`, and remembers it.
    pub async fn set(self: &Arc<Self>, enabled: bool, port: u16) -> Result<(), String> {
        kairo_remote::save_prefs(&self.file, &Prefs { enabled, port })
            .map_err(|e| e.to_string())?;
        // Dropping the server closes the port and stops advertising.
        lock(&self.server).take();
        *lock(&self.error) = None;
        if enabled {
            self.start(port).await;
        } else {
            (self.on_change)();
        }
        match lock(&self.error).clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub fn status(&self) -> CompanionStatus {
        let prefs = kairo_remote::load_prefs(&self.file);
        let server = lock(&self.server);
        let Some(server) = server.as_ref() else {
            return CompanionStatus {
                enabled: prefs.enabled,
                port: prefs.port,
                running: false,
                error: lock(&self.error).clone(),
                name: machine_name(),
                ..CompanionStatus::default()
            };
        };
        CompanionStatus {
            enabled: prefs.enabled,
            port: server.local_addr().port(),
            running: true,
            error: None,
            name: machine_name(),
            fingerprint: server.fingerprint().to_owned(),
            pairing: match server.pairing() {
                kairo_remote::PairingView::Closed => CompanionPairing::Closed,
                kairo_remote::PairingView::Open { seconds_left } => {
                    CompanionPairing::Open { seconds_left }
                }
                kairo_remote::PairingView::Asking { name, ip } => {
                    CompanionPairing::Asking { name, ip }
                }
            },
            clients: server
                .clients()
                .into_iter()
                .map(|c| CompanionClient {
                    id: c.id,
                    name: c.name,
                    ip: c.ip,
                    connected: c.connected,
                })
                .collect(),
        }
    }

    pub fn pairing(&self, open: bool) {
        if let Some(server) = lock(&self.server).as_ref() {
            if open {
                server.open_pairing();
            } else {
                server.close_pairing();
            }
        }
    }

    pub fn answer(&self, allow: bool) {
        if let Some(server) = lock(&self.server).as_ref() {
            server.answer(allow);
        }
    }

    pub fn revoke(&self, id: &str) {
        if let Some(server) = lock(&self.server).as_ref() {
            server.revoke(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairo_domain::overlay::{OverlayContentKind, OverlayOutputKind};
    use kairo_domain::overlay_defaults::{
        DEFAULT_OVERLAY_SETTINGS, DEFAULT_OVERLAY_THEME, make_overlay_output,
    };
    use kairo_domain::theme_library::create_custom_theme;

    #[test]
    fn looks_follow_a_screens_theme_for_each_kind() {
        let mut settings = AppSettings::defaults(DEFAULT_OVERLAY_SETTINGS.clone());
        settings.overlay.outputs = vec![make_overlay_output("main", OverlayOutputKind::Screen)];
        let theme =
            |name, kind, id| create_custom_theme(name, &DEFAULT_OVERLAY_THEME, kind, 1.0, id);
        settings.theme_library = vec![
            theme("Full", OverlayContentKind::Scripture, "s1"),
            theme("Lower third", OverlayContentKind::Lyrics, "l1"),
        ];
        let screen = settings.overlay.outputs[0].id.clone();
        for theme_id in ["s1", "l1"] {
            let op = Op::Assign {
                theme_id: theme_id.into(),
                output_id: screen.clone(),
            };
            ui_theme::ops::apply(&mut settings, &op).unwrap();
        }
        let value = looks(&settings);
        assert_eq!(
            value["items"],
            json!([
                { "id": "s1", "name": "Full", "kind": "scripture" },
                { "id": "l1", "name": "Lower third", "kind": "lyrics" },
            ])
        );
        assert_eq!(value["screens"][0]["id"], json!(screen));
        assert_eq!(value["screens"][0]["scripture"], "s1");
        assert_eq!(value["screens"][0]["lyrics"], "l1");
    }
}
