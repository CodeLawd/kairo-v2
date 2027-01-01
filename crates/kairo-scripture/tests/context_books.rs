use kairo_scripture::{
    live_detector::{LiveCitationDetector, LocalEvidence, TranscriptEvent, TranscriptKind},
    model_detector::DetectionType,
    service::QuoteCandidate,
};

fn hear(d: &mut LiveCitationDetector, at_ms: u64, text: &str, books: &[&str]) -> Vec<String> {
    let mut lookup = |chapter: u32, verse: u32| {
        books
            .iter()
            .map(|book| QuoteCandidate {
                book: book.to_string(),
                chapter: chapter.into(),
                verse: verse.into(),
                text: "A farmer went out to sow his seed in the field".into(),
            })
            .collect()
    };
    d.process_with_evidence(
        TranscriptEvent {
            at_ms,
            kind: TranscriptKind::Final,
            text,
            audio_epoch: Some(1),
        },
        LocalEvidence {
            parallel: Some(&mut lookup),
            ..Default::default()
        },
    )
    .into_iter()
    .filter(|e| e.detection_type == DetectionType::Partial)
    .map(|e| {
        assert!(!e.displays());
        e.reference.book.to_owned()
    })
    .collect()
}

#[test]
fn a_unique_reading_offers_an_alternative_once_without_changing_the_active_book() {
    let mut d = LiveCitationDetector::default();
    let books = &["Luke", "Luke"];
    assert!(hear(&mut d, 0, "Mark chapter 8, verse 5.", books).is_empty());
    assert!(hear(&mut d, 1000, "A farmer went out", books).is_empty());
    assert_eq!(
        hear(&mut d, 2400, "to sow his seed in the field.", books),
        ["Luke"]
    );
    assert!(
        hear(
            &mut d,
            3000,
            "A farmer went out to sow his seed in the field.",
            books
        )
        .is_empty()
    );
    assert_eq!(
        d.process(TranscriptEvent {
            at_ms: 4000,
            kind: TranscriptKind::Final,
            text: "Verse 6",
            audio_epoch: Some(1)
        })[0]
            .reference
            .book,
        "Mark"
    );
}

#[test]
fn conflicting_weak_stale_or_cancelled_evidence_stays_silent() {
    for (books, delay, quote) in [
        (
            &["Luke", "Matthew"][..],
            1000,
            "A farmer went out to sow his seed in the field.",
        ),
        (
            &["Mark"],
            1000,
            "A farmer went out to sow his seed in the field.",
        ),
        (
            &["Luke"],
            45000,
            "A farmer went out to sow his seed in the field.",
        ),
        (&["Luke"], 1000, "I saw a farmer and a field."),
    ] {
        let mut d = LiveCitationDetector::default();
        hear(&mut d, 0, "Mark 8:5", books);
        assert!(hear(&mut d, delay, quote, books).is_empty());
    }
    let mut d = LiveCitationDetector::default();
    hear(&mut d, 0, "Mark 8:5", &["Luke"]);
    d.operator_took_over();
    assert!(
        hear(
            &mut d,
            2000,
            "A farmer went out to sow his seed in the field.",
            &["Luke"]
        )
        .is_empty()
    );
}

#[test]
fn a_shared_opening_is_insufficient_and_a_repeated_address_is_not_a_second_card() {
    let mut d = LiveCitationDetector::default();
    let books = &["Luke"];
    hear(&mut d, 0, "Mark 8:5", books);
    assert!(
        hear(
            &mut d,
            1000,
            "A farmer went out to sow his seed and returned home.",
            books
        )
        .is_empty()
    );
    hear(&mut d, 2000, "Luke 8:5", books);
    hear(&mut d, 3000, "8, verse 5.", books);
    assert!(
        hear(
            &mut d,
            4000,
            "A farmer went out to sow his seed in the field.",
            books
        )
        .is_empty()
    );
}

#[test]
fn an_early_or_disconnected_reading_cannot_supply_a_book() {
    let mut d = LiveCitationDetector::default();
    let books = &["Luke"];
    hear(&mut d, 0, "Mark 8:5", books);
    d.process(TranscriptEvent {
        at_ms: 1000,
        kind: TranscriptKind::Interim,
        text: "a farmer went out",
        audio_epoch: Some(2),
    });
    assert!(
        hear(
            &mut d,
            2000,
            "A farmer went out to sow his seed in the field.",
            books
        )
        .is_empty()
    );
}

mod common;

#[test]
fn local_lookup_is_scoped_to_the_requested_numbers_across_books() {
    let dir = tempfile::tempdir().unwrap();
    let db = common::open_dest_with_kjv(dir.path());
    let fixture = [(42, 3, 16), (41, 3, 16), (43, 3, 15)]
        .into_iter()
        .map(|(book_id, chapter, verse)| kairo_store::db::PackVerse {
            book_id,
            chapter,
            verse,
            text: "A synthetic verse.".to_owned(),
        })
        .collect();
    common::block_on(db.import_translation("TEST", "Test", "en", fixture, false)).unwrap();
    let service = common::service_with_db(db);
    let rows = common::block_on(service.parallel_verses(3, 16)).unwrap();
    let mut books: Vec<_> = rows.iter().map(|r| r.book.as_str()).collect();
    books.sort_unstable();
    assert_eq!(books, ["John", "Luke", "Mark"]);
}
