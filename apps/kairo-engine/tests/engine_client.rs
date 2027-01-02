//! The orchestrator's `EngineClient` against the real engine.

use kairo_core::engine::*;
use kairo_domain::documents::DocumentSlide;
use kairo_domain::overlay::OverlayOutputKind;
use kairo_domain::overlay_defaults::{DEFAULT_OVERLAY_THEME, make_overlay_output};
use kairo_engine_proto::*;
use kairo_orchestrator::clients::{EngineClient, ShowKind};
use kairo_orchestrator::engine::EngineSurfaces;
use std::time::{Duration, Instant};

mod common;
use common::until;

const ENGINE: &str = env!("CARGO_BIN_EXE_kairo-engine");

fn display_surface(output: &str, binding: DisplayBinding) -> Command {
    Command::OpenSurface(SurfaceSpec {
        output: output.into(),
        label: "Kairo test output".into(),
        sink: SinkSpec::Display(DisplaySink {
            binding,
            rehearsal: true,
            frame_height: 1080,
        }),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn engine_client_follows_program_surface_rules() {
    let mut options = EngineOptions::new(ENGINE);
    options.grace = Duration::from_secs(2);
    options.heartbeat_timeout = common::STALL;
    let engine = EngineHandle::spawn(options);
    let mut events = engine.subscribe();
    let mut status = engine.watch_status();
    loop {
        match status.borrow_and_update().clone() {
            EngineStatus::Running { .. } => break,
            EngineStatus::Restarting { reason } | EngineStatus::Failed { reason }
                if reason.contains("exit status: 70")
                    && std::env::var_os("KAIRO_REQUIRE_ENGINE").is_none() =>
            {
                eprintln!("skipped: no window system ({reason})");
                return;
            }
            EngineStatus::Failed { reason } => panic!("{reason}"),
            _ => {}
        }
        tokio::time::timeout(Duration::from_secs(10), status.changed())
            .await
            .expect("engine start")
            .unwrap();
    }
    // Recording's state arrives unasked, or Start stays off for good.
    let capture = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(EngineEvent::Engine(Event::Capture(value))) = events.recv().await {
                break value
                    .decode::<kairo_domain::capture::CaptureStatus>()
                    .unwrap();
            }
        }
    })
    .await
    .expect("capture status on connect");
    assert_eq!(capture.available, cfg!(target_os = "macos"));
    assert!(!capture.recording);
    let surfaces = EngineSurfaces::new(engine.clone());
    let mut screen = make_overlay_output("screen", OverlayOutputKind::Screen);
    screen.enabled = true;
    let mut ndi = make_overlay_output("ndi", OverlayOutputKind::Ndi);
    ndi.enabled = true;
    let mut gone = make_overlay_output("gone", OverlayOutputKind::Screen);
    gone.enabled = true;
    surfaces.set_outputs(vec![screen.clone(), ndi.clone(), gone.clone()]);

    until("displays", || !engine.displays().is_empty()).await;
    let display = engine.displays()[0].clone();
    engine.command(display_surface(
        "screen",
        DisplayBinding {
            display_id: Some(display.id),
            label: display.label.clone(),
            size: Some((display.bounds.width, display.bounds.height)),
        },
    ));
    engine.command(display_surface(
        "gone",
        DisplayBinding {
            display_id: Some(u32::MAX),
            label: "Not attached".into(),
            size: Some((1, 1)),
        },
    ));
    engine.command(Command::OpenSurface(SurfaceSpec {
        output: "ndi".into(),
        label: "NDI".into(),
        sink: SinkSpec::Ndi {
            name: "Kairo".into(),
        },
    }));
    until("statuses", || {
        ["screen", "gone", "ndi"]
            .iter()
            .all(|o| engine.surface_status(o).is_some())
    })
    .await;

    // A display that is not attached parks. NDI runs when the runtime is in
    // the app folder; without it the feed says why, as Electron did.
    assert_eq!(
        surfaces.unavailable_reason(&gone).as_deref(),
        Some("Display not connected")
    );
    if std::env::var_os("KAIRO_NDI_RUNTIME").is_none() {
        assert_eq!(
            surfaces.unavailable_reason(&ndi).as_deref(),
            Some("NDI sender unavailable")
        );
        // No runtime, no NDI sound: the operator hides the NDI audio option.
        assert!(!kairo_output::manager::ndi_audio_supported(&engine).await);
    } else {
        assert!(kairo_output::manager::ndi_audio_supported(&engine).await);
    }
    assert_eq!(surfaces.unavailable_reason(&screen), None);
    let live: Vec<String> = surfaces
        .live_targets(None)
        .into_iter()
        .map(|o| o.id)
        .collect();
    // The feed is drawn for the operator's monitor with or without its
    // runtime; the parked screen is not.
    assert_eq!(live, ["screen", "ndi"]);
    let mut media_only = screen.clone();
    media_only.show.backgrounds = false;
    surfaces.set_outputs(vec![media_only, gone.clone()]);
    assert_eq!(surfaces.live_targets(Some(ShowKind::Media)).len(), 1);
    assert!(
        surfaces
            .live_targets(Some(ShowKind::Backgrounds))
            .is_empty()
    );
    let mut no_docs = screen.clone();
    no_docs.show.documents = false;
    no_docs.show.media = false;
    surfaces.set_outputs(vec![no_docs, gone.clone()]);
    assert!(surfaces.live_targets(Some(ShowKind::Documents)).is_empty());
    assert!(surfaces.live_targets(Some(ShowKind::Media)).is_empty());
    assert_eq!(surfaces.live_targets(Some(ShowKind::Backgrounds)).len(), 1);
    assert_eq!(surfaces.all_surfaces(), ["screen", "gone", "ndi"]);

    let theme = DEFAULT_OVERLAY_THEME.clone();
    assert!(
        !surfaces
            .show_slide(
                "gone".into(),
                "Ps 1".into(),
                "x".into(),
                theme.clone(),
                None,
                None
            )
            .await
    );
    assert!(
        !surfaces
            .set_background("screen".into(), theme.background.clone())
            .await,
        "nothing painted yet"
    );
    assert_eq!(surfaces.shown_text("screen"), None);
    assert!(
        surfaces
            .show_slide(
                "screen".into(),
                "John 3:16".into(),
                "For God".into(),
                theme.clone(),
                None,
                None
            )
            .await
    );
    assert!(
        surfaces
            .set_background("screen".into(), theme.background.clone())
            .await
    );

    let shown = surfaces.shown_text("screen").unwrap();
    assert_eq!(
        (shown.reference.as_str(), shown.text.as_str()),
        ("John 3:16", "For God")
    );
    assert_eq!(shown.theme, theme, "the theme survives the trip");

    if !common::screen_locked() {
        verify_scripture_frames(&engine).await;
    }

    let page = |n: f64| DocumentSlide {
        id: "deck".into(),
        page: n,
        path: format!("/tmp/page-{n}.png"),
        width: 1920.0,
        height: 1080.0,
        videos: vec![],
    };
    assert!(
        !surfaces
            .swap_document_page("screen".into(), "/tmp/p2.png".into(), Some(page(2.0)))
            .await
    );
    let started = Instant::now();
    assert!(
        surfaces
            .show_document("screen".into(), theme.clone(), Some(page(1.0)))
            .await
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    let state = engine.surface_state("screen").unwrap();
    assert!(state.document_mode);
    assert_eq!(surfaces.shown_text("screen"), None, "a document is up");
    let shown: serde_json::Value = state.last_render.unwrap().theme.value().unwrap();
    assert_eq!(
        shown["background"]["blurPx"], 0.0,
        "documents drop the blur"
    );
    assert!(
        surfaces
            .swap_document_page("screen".into(), "/tmp/p2.png".into(), Some(page(2.0)))
            .await
    );

    assert!(surfaces.clear_text("screen".into(), None).await);
    surfaces.clear("screen".into()).await;
    assert!(
        !surfaces.clear_text("screen".into(), None).await,
        "nothing painted after clear"
    );

    // The engine applied exactly what the client decided.
    let expected: Vec<SurfaceState> = engine
        .surfaces()
        .iter()
        .filter_map(|o| engine.surface_state(o))
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(Reply::State(state)) = engine.query(Query::State).await
            && state == expected
        {
            break;
        }
        assert!(Instant::now() < deadline, "engine state differs");
    }
    assert_eq!(
        engine
            .query(Query::VideoEnded {
                output: "screen".into()
            })
            .await,
        Some(Reply::VideoEnded(true))
    );
    assert_eq!(
        engine
            .query(Query::VideoEnded {
                output: "missing".into()
            })
            .await,
        Some(Reply::UnknownSurface)
    );
    engine.shutdown();
}

/// A video card output with no card still composes, so the operator's
/// monitor previews what it would show (113, item 18).
#[tokio::test(flavor = "multi_thread")]
async fn a_card_output_without_its_card_still_composes() {
    let mut options = EngineOptions::new(ENGINE);
    options.grace = Duration::from_secs(2);
    options.heartbeat_timeout = common::STALL;
    let engine = EngineHandle::spawn(options);
    let mut status = engine.watch_status();
    loop {
        match status.borrow_and_update().clone() {
            EngineStatus::Running { .. } => break,
            EngineStatus::Restarting { reason } | EngineStatus::Failed { reason }
                if reason.contains("exit status: 70")
                    && std::env::var_os("KAIRO_REQUIRE_ENGINE").is_none() =>
            {
                eprintln!("skipped: no window system ({reason})");
                return;
            }
            EngineStatus::Failed { reason } => panic!("{reason}"),
            _ => {}
        }
        tokio::time::timeout(Duration::from_secs(10), status.changed())
            .await
            .expect("engine start")
            .unwrap();
    }
    let surfaces = EngineSurfaces::new(engine.clone());
    let mut card = make_overlay_output("card", OverlayOutputKind::Device);
    card.enabled = true;
    surfaces.set_outputs(vec![card.clone()]);
    engine.command(Command::OpenSurface(SurfaceSpec {
        output: "card".into(),
        label: "Video card (card)".into(),
        sink: SinkSpec::Device {
            port_id: String::new(),
            mode_id: String::new(),
            key_fill: false,
        },
    }));
    until("card status", || engine.surface_status("card").is_some()).await;
    assert!(
        surfaces.unavailable_reason(&card).is_some(),
        "no card is attached"
    );
    assert!(surfaces.composes(&card), "the program still composes");
    assert_eq!(
        surfaces
            .live_targets(None)
            .into_iter()
            .map(|o| o.id)
            .collect::<Vec<_>>(),
        ["card"]
    );
    let sent = engine.command(Command::ShowSlide {
        output: "card".into(),
        source: "card".into(),
        slide: SlideContent {
            reference: "John 3:16".into(),
            text: "For God so loved the world".into(),
            theme: Json::encode(&*DEFAULT_OVERLAY_THEME),
            colored_lines: None,
            column: None,
        },
        instant: true,
    });
    assert!(sent.accepted);
    assert!(
        engine
            .wait_frame("card", sent.seq, Duration::from_secs(5))
            .await,
        "the slide reaches a composed frame"
    );

    // What a scripture trace waits for (plan 012): a push to its frame.
    assert!(!surfaces.slide_frame("none".into()).await);
    let mut waits = Vec::new();
    for verse in 1..=100 {
        let pushed = std::time::Instant::now();
        assert!(
            surfaces
                .show_slide(
                    "card".into(),
                    format!("John 3:{verse}"),
                    format!("Verse {verse}: for God so loved the world"),
                    DEFAULT_OVERLAY_THEME.clone(),
                    None,
                    None
                )
                .await
        );
        assert!(surfaces.slide_frame("card".into()).await, "verse {verse}");
        waits.push(pushed.elapsed());
    }
    waits.sort();
    eprintln!(
        "push to frame: p50 {:?} p95 {:?} p99 {:?}",
        waits[49], waits[94], waits[98]
    );
}

/// Use the rehearsal display above. Wait for each individual command so a
/// transient wrong slide cannot disappear behind the final correct frame.
async fn verify_scripture_frames(engine: &EngineHandle) {
    use kairo_orchestrator::detector::{Detector, DetectorEvent, LiveDetector, can_auto_present};
    let detector = LiveDetector::new(None, Default::default(), None, std::sync::Arc::new(|| None));
    let mut notices = detector.subscribe();
    let mut frames = engine.subscribe();
    let mut transitions = Vec::new();
    for (index, phrase) in [
        "Don't show 1 Corinthians 13:4 yet",
        "Put it up now",
        "We'll turn to Romans 8:28 later",
        "John three sixteen, sorry, seventeen",
    ]
    .iter()
    .enumerate()
    {
        detector.on_final(
            &serde_json::from_value(serde_json::json!({
                "id": index.to_string(), "text": phrase, "words": [],
                "timestamp": index, "duration": 1, "isFinal": true
            }))
            .unwrap(),
        );
        while !notices.is_empty() {
            let DetectorEvent::Detection(refs) = notices.try_recv().unwrap() else {
                continue;
            };
            for r in refs.iter().filter(|r| can_auto_present(r)) {
                let reference = format!("{} {}:{}", r.book, r.chapter, r.verse_start);
                let sent = engine.command(Command::ShowSlide {
                    output: "screen".into(),
                    source: "screen".into(),
                    slide: SlideContent {
                        reference: reference.clone(),
                        text: reference.clone(),
                        theme: Json::encode(&*DEFAULT_OVERLAY_THEME),
                        colored_lines: None,
                        column: None,
                    },
                    instant: true,
                });
                assert!(sent.accepted);
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        if let EngineEvent::Engine(Event::FrameCommitted { output, seq }) =
                            frames.recv().await.unwrap()
                            && output == "screen"
                            && seq == sent.seq
                        {
                            break;
                        }
                    }
                })
                .await
                .expect("scripture command reached the rehearsal display");
                transitions.push((index, reference));
            }
        }
    }
    detector.destroy();
    assert_eq!(
        transitions,
        [(1, "1 Corinthians 13:4".into()), (3, "John 3:17".into())]
    );
}
