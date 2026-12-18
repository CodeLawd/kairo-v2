//! Companion: turn Companion Control on, pair a device while the pairing
//! window is open, and revoke paired devices. The Allow prompt lives here,
//! where the operator opened the window; leaving the pane closes it.

use crate::backend::{CompanionPairing, CompanionStatus};
use crate::widgets;
use crate::window::SettingsWindow;
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Task, div, prelude::FluentBuilder, px,
};
use kairo_ui_kit::KairoThemeExt;
use kairo_ui_kit::components::modal::OverlaySurface;
use kairo_ui_kit::tokens::{TextStep, text};
use std::time::Duration;

/// Element ids, for tests.
pub mod ids {
    pub const ENABLED: &str = "settings-companion-enabled";
    pub const ERROR: &str = "settings-companion-error";
    pub const ADDRESS: &str = "settings-companion-address";
    pub const PAIR: &str = "settings-companion-pair";
    pub const CANCEL_PAIR: &str = "settings-companion-cancel-pair";
    pub const PROMPT: &str = "settings-companion-prompt";
    pub const ALLOW: &str = "settings-companion-allow";
    pub const DENY: &str = "settings-companion-deny";
    pub const NO_CLIENTS: &str = "settings-companion-none";
    /// `settings-companion-revoke-<index>`.
    pub fn revoke(index: usize) -> String {
        format!("settings-companion-revoke-{index}")
    }
}

/// The Companion pane's state.
#[derive(Default)]
pub struct CompanionPane {
    pub status: CompanionStatus,
    /// Turning it on or off is under way.
    pub busy: bool,
    /// Why the last switch failed.
    pub error: Option<String>,
    /// Redraws the countdown while the pairing window is open.
    tick: Option<Task<()>>,
}

impl SettingsWindow {
    pub(crate) fn open_companion(&mut self, cx: &mut Context<Self>) {
        self.read_companion(cx);
        self.companion.tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let open = this.update(cx, |this, cx| {
                    let pairing =
                        !matches!(this.companion.status.pairing, CompanionPairing::Closed);
                    if pairing {
                        this.read_companion(cx);
                    }
                });
                if open.is_err() {
                    break;
                }
            }
        }));
    }

    /// Leaving the pane ends pairing: nobody is there to answer.
    pub(crate) fn close_companion(&mut self, cx: &mut Context<Self>) {
        self.companion.tick = None;
        if !matches!(self.companion.status.pairing, CompanionPairing::Closed) {
            self.backend.companion_pairing(false);
            self.read_companion(cx);
        }
    }

    pub(crate) fn read_companion(&mut self, cx: &mut Context<Self>) {
        let status = self.backend.companion();
        if self.companion.status != status {
            self.companion.status = status;
            cx.notify();
        }
    }

    /// Turns Companion Control on or off.
    pub fn set_companion(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.companion.busy = true;
        self.companion.error = None;
        let request = self
            .backend
            .companion_set(enabled, self.companion.status.port.max(1));
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                this.companion.busy = false;
                this.companion.error = result.err();
                this.read_companion(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn companion_pairing(&mut self, open: bool, cx: &mut Context<Self>) {
        self.backend.companion_pairing(open);
        self.read_companion(cx);
    }

    pub fn companion_answer(&mut self, allow: bool, cx: &mut Context<Self>) {
        self.backend.companion_answer(allow);
        self.read_companion(cx);
    }

    pub fn companion_revoke(&mut self, id: String, cx: &mut Context<Self>) {
        self.backend.companion_revoke(id);
        self.read_companion(cx);
    }

    pub(crate) fn render_companion(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let k = *cx.kairo();
        let entity = cx.entity();
        let status = self.companion.status.clone();
        let on = status.enabled;
        let busy = self.companion.busy;
        let error = self.companion.error.clone().or(status.error.clone());

        let switch = widgets::row(
            "Allow remote control",
            Some(
                "Let Bitfocus Companion, Stream Deck and other apps on this network control Kairo.",
            ),
            widgets::toggle(cx, ids::ENABLED, "Allow remote control", on, {
                let entity = entity.clone();
                move |on, _, cx| entity.update(cx, |this, cx| this.set_companion(on, cx))
            }),
            cx,
        );
        let mut control = vec![switch];
        if status.running {
            control.push(widgets::row(
                "Listed on the network as",
                Some(format!(
                    "If it isn’t listed, choose Manual and enter this computer’s IP address and port {}.",
                    status.port
                )),
                div()
                    .id(ids::ADDRESS)
                    .test_support()
                    .text_size(text::SM.size)
                    .text_color(k.text(TextStep::T300))
                    .child(format!("Kairo – {}", status.name)),
                cx,
            ));
        }
        if busy {
            control.push(widgets::row("Starting…", None::<SharedString>, div(), cx));
        }

        let pairing = match &status.pairing {
            _ if !status.running => None,
            CompanionPairing::Closed => Some(widgets::row(
                "Pair a device",
                Some(
                    "Opens pairing for 2 minutes. Then add Kairo in Companion (or your remote app) and pick this computer.",
                ),
                widgets::button(ids::PAIR, "Pair a device", false, {
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.companion_pairing(true, cx))
                }),
                cx,
            )),
            CompanionPairing::Open { seconds_left } => Some(widgets::row(
                "Waiting for a device…",
                Some(format!(
                    "In Companion, add the Kairo connection and pick “Kairo – {}”. Pairing closes in {}:{:02}.",
                    status.name,
                    seconds_left / 60,
                    seconds_left % 60
                )),
                widgets::button(ids::CANCEL_PAIR, "Cancel", false, {
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.companion_pairing(false, cx))
                }),
                cx,
            )),
            CompanionPairing::Asking { name, ip } => Some(
                v_flex()
                    .id(ids::PROMPT)
                    .test_support()
                    .role(Role::AlertDialog)
                    .aria_label("Allow this device to control Kairo?")
                    .gap_3()
                    .m_2()
                    .p_3()
                    .popup_surface(cx)
                    .child(
                        div()
                            .text_size(text::SM.size)
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(k.text_primary)
                            .child(format!("Allow “{name}” at {ip} to control Kairo?")),
                    )
                    .child(widgets::muted(
                        "It can clear what’s on your screens. Only allow a device you just added.",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(widgets::button(ids::DENY, "Deny", false, {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| this.companion_answer(false, cx))
                                }
                            }))
                            .child(
                                Button::new(ids::ALLOW)
                                    .cursor_pointer()
                                    .primary()
                                    .small()
                                    .label("Allow")
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                this.companion_answer(true, cx)
                                            })
                                        }
                                    }),
                            ),
                    )
                    .into_any_element(),
            ),
        };
        control.extend(pairing);

        let clients: Vec<AnyElement> = if status.clients.is_empty() {
            vec![
                div()
                    .id(ids::NO_CLIENTS)
                    .test_support()
                    .px(px(14.))
                    .py_3()
                    .text_size(text::XS.size)
                    .text_color(k.text(TextStep::T500))
                    .child("No devices paired yet.")
                    .into_any_element(),
            ]
        } else {
            status
                .clients
                .iter()
                .enumerate()
                .map(|(ix, client)| {
                    let id = client.id.clone();
                    widgets::row(
                        &client.name,
                        Some(format!(
                            "{} · {}",
                            client.ip,
                            if client.connected {
                                "Connected"
                            } else {
                                "Not connected"
                            }
                        )),
                        widgets::button(SharedString::from(ids::revoke(ix)), "Revoke", false, {
                            let entity = entity.clone();
                            move |_, _, cx| {
                                let id = id.clone();
                                entity.update(cx, |this, cx| this.companion_revoke(id, cx))
                            }
                        }),
                        cx,
                    )
                })
                .collect()
        };

        v_flex()
            .gap_5()
            .when_some(error, |this, error| {
                this.child(
                    div()
                        .id(ids::ERROR)
                        .test_support()
                        .role(Role::Alert)
                        .child(widgets::notice("settings-companion-notice", error, cx)),
                )
            })
            .child(widgets::group(None, None, control, cx))
            .child(widgets::group(
                Some("Paired devices"),
                Some("Revoke a device to stop it controlling Kairo at once."),
                clients,
                cx,
            ))
            .into_any_element()
    }
}
