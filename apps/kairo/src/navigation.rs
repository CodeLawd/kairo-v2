//! Next and Previous from anywhere: a clicker's Page Down and Page Up, and
//! Companion's Next and Previous, step the same thing
//! (`plans/006-companion-control.md`, Phase 2). Text on the screens wins:
//! scripture or a lyric over a live deck steps the text, not the deck.

use std::sync::{Arc, Mutex};

use gpui_kit::{App, WeakEntity};
use kairo_domain::program::ProgramState;
use kairo_orchestrator::clients::ProgramClient;
use kairo_output::program::ProgramService;
use kairo_remote::Outcome;
use tokio::sync::{mpsc, oneshot};
use ui_documents::DocumentsPage;
use ui_lyrics::model::Lyrics;
use ui_scripture::Scripture;
use ui_scripture::rows::GridKey;

/// What Next and Previous would step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Scripture,
    Lyrics,
    Document,
    Nothing,
}

impl Source {
    pub fn id(self) -> Option<&'static str> {
        match self {
            Source::Scripture => Some("scripture"),
            Source::Lyrics => Some("lyrics"),
            Source::Document => Some("document"),
            Source::Nothing => None,
        }
    }
}

/// The source rule. A document push leaves `current` set with no text, so
/// "text on air" means text someone can read.
pub fn source(scripture_live: bool, text_live: bool, document_live: bool) -> Source {
    if scripture_live {
        Source::Scripture
    } else if text_live {
        Source::Lyrics
    } else if document_live {
        Source::Document
    } else {
        Source::Nothing
    }
}

/// What is live in the program, without the window.
pub fn program_source(program: &ProgramService, document_live: bool) -> Source {
    let state = program.state();
    let current = state.current.as_ref();
    source(
        current.is_some() && program.scripture().is_some(),
        current.is_some_and(|c| !c.text.trim().is_empty()),
        document_live,
    )
}

/// A lyric slide is what `state` shows: text that is no scripture (a
/// document page has none).
pub fn shows_lyric(program: &ProgramService, state: &ProgramState) -> bool {
    program.scripture().is_none()
        && state
            .current
            .as_ref()
            .is_some_and(|c| !c.text.trim().is_empty())
}

/// The screens that can step, held weakly so a closed window drops them.
#[derive(Clone)]
pub struct Targets {
    pub program: Arc<ProgramService>,
    pub lyrics: WeakEntity<Lyrics>,
    pub scripture: WeakEntity<Scripture>,
    pub documents: WeakEntity<DocumentsPage>,
}

impl Targets {
    pub fn live_page(&self, cx: &App) -> Option<(usize, usize)> {
        self.documents
            .upgrade()
            .and_then(|d| d.read(cx).live_position())
    }

    pub fn source(&self, cx: &App) -> Source {
        program_source(&self.program, self.live_page(cx).is_some())
    }

    /// One step forward (`delta > 0`) or back. Applied means it was sent;
    /// the screens show it a moment later.
    pub fn step(&self, delta: i8, cx: &mut App) -> Outcome {
        let forward = delta > 0;
        let closed = || Outcome::failed("Kairo's window is closed");
        match self.source(cx) {
            Source::Nothing => Outcome::nothing_live(),
            Source::Lyrics => {
                let Some(lyrics) = self.lyrics.upgrade() else {
                    return closed();
                };
                // While a slide is being sent, `arrow` keeps the step for later.
                let waiting = lyrics.read(cx).pushing().is_some();
                match lyrics.update(cx, |m, cx| m.arrow(forward, cx)) {
                    Some(_) => Outcome::applied(),
                    None if waiting => Outcome::applied(),
                    None => Outcome::at_end(),
                }
            }
            Source::Scripture => {
                let Some(scripture) = self.scripture.upgrade() else {
                    return closed();
                };
                let key = if forward {
                    GridKey::Right
                } else {
                    GridKey::Left
                };
                let moved = scripture.update(cx, |m, cx| {
                    let before = m.active();
                    m.grid_key(Some(key), cx);
                    m.active() != before
                });
                if moved {
                    Outcome::applied()
                } else {
                    Outcome::at_end()
                }
            }
            Source::Document => {
                let Some(documents) = self.documents.upgrade() else {
                    return closed();
                };
                let Some((page, count)) = documents.read(cx).live_position() else {
                    return Outcome::nothing_live();
                };
                if (forward && page + 1 >= count) || (!forward && page == 0) {
                    return Outcome::at_end();
                }
                documents.update(cx, |p, cx| p.step_live(delta as isize, cx));
                Outcome::applied()
            }
        }
    }
}

type Request = (i8, oneshot::Sender<Outcome>);

/// The window's end of the remote's Next and Previous.
static NAVIGATOR: Mutex<Option<mpsc::UnboundedSender<Request>>> = Mutex::new(None);

/// The live deck's page and page count, kept for the remote's state.
static LIVE_PAGE: Mutex<Option<(usize, usize)>> = Mutex::new(None);

pub fn live_page() -> Option<(usize, usize)> {
    *LIVE_PAGE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lets the remote step the window's screens, on the main thread.
pub fn install(targets: Targets, cx: &mut App) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Request>();
    *NAVIGATOR.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    if let Some(documents) = targets.documents.upgrade() {
        cx.observe(&documents, |page, cx| {
            *LIVE_PAGE.lock().unwrap_or_else(|e| e.into_inner()) = page.read(cx).live_position();
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        while let Some((delta, reply)) = rx.recv().await {
            let outcome = cx.update(|cx| targets.step(delta, cx));
            let _ = reply.send(outcome);
        }
    })
    .detach();
}

/// Steps from the remote server's side.
pub async fn request(delta: i8) -> Outcome {
    let (tx, rx) = oneshot::channel();
    let sent = NAVIGATOR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|n| n.send((delta, tx)).is_ok());
    if !sent {
        return Outcome::failed("Kairo's window is closed");
    }
    rx.await
        .unwrap_or_else(|_| Outcome::failed("Kairo's window is closed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_on_air_wins_over_a_live_deck() {
        assert_eq!(source(true, true, true), Source::Scripture);
        assert_eq!(source(false, true, true), Source::Lyrics);
        assert_eq!(source(false, false, true), Source::Document);
        assert_eq!(source(false, false, false), Source::Nothing);
        // Scripture's slide always carries text; the flag decides.
        assert_eq!(source(true, false, false), Source::Scripture);
    }

    #[tokio::test]
    async fn without_a_window_the_remote_is_told_so() {
        let outcome = request(1).await;
        assert_eq!(outcome.outcome, kairo_remote::OutcomeKind::Failed);
    }
}

#[cfg(test)]
#[path = "navigation_tests.rs"]
mod gpui_tests;
