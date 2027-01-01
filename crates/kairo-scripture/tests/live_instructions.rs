//! What a preacher asks for across pauses: holds, deferrals, corrections and
//! references dictated in pieces (plan 012).

use kairo_scripture::citation::ExplicitCitation;
use kairo_scripture::live_detector::{
    CitationEmission, LiveCitationDetector, SpeechAction, TranscriptEvent, TranscriptKind,
};
use kairo_scripture::model_detector::DetectionType;

#[derive(Default)]
struct Service {
    detector: LiveCitationDetector,
    now: u64,
}

impl Service {
    fn hear(&mut self, kind: TranscriptKind, text: &str) -> Vec<CitationEmission> {
        self.now += 100;
        self.detector.process(TranscriptEvent {
            at_ms: self.now,
            kind,
            text,
            audio_epoch: Some(1),
        })
    }

    fn say(&mut self, text: &str) -> Vec<String> {
        show(self.hear(TranscriptKind::Final, text))
    }

    fn interim(&mut self, text: &str) -> Vec<String> {
        show(self.hear(TranscriptKind::Interim, text))
    }

    fn wait(&mut self, seconds: u64) -> Vec<String> {
        self.now += seconds * 1_000;
        show(self.detector.advance_to(self.now))
    }
}

fn name(r: &ExplicitCitation) -> String {
    let end = r.verse_end.map_or_else(String::new, |e| format!("-{e}"));
    format!("{} {}:{}{end}", r.book, r.chapter, r.verse_start)
}

/// A request to display is its reference alone; anything else is labelled.
fn show(found: Vec<CitationEmission>) -> Vec<String> {
    found
        .iter()
        .map(|e| {
            let name = name(&e.reference);
            match e.action {
                SpeechAction::Display if e.detection_type == DetectionType::Partial => {
                    format!("suggest {name}")
                }
                SpeechAction::Display => name,
                SpeechAction::Hold => format!("hold {name}"),
                SpeechAction::Defer => format!("defer {name}"),
                SpeechAction::Mention => format!("mention {name}"),
            }
        })
        .collect()
}

#[test]
fn one_final_resolves_what_it_asks_for() {
    for (text, expected) in [
        (
            "Give me the sixteenth verse of the third chapter of John",
            &["John 3:16"][..],
        ),
        (
            "The twenty-eighth verse of the eighth chapter of Romans",
            &["Romans 8:28"],
        ),
        (
            "Second epistle of Paul to Timothy chapter one verse seven",
            &["2 Timothy 1:7"],
        ),
        ("The last verse of Romans eight", &["Romans 8:39"]),
        ("The last verse of the book of Jude", &["Jude 1:25"]),
        ("The last verse of John", &[]),
        (
            "Romans eight twenty-eight down to thirty",
            &["Romans 8:28-30"],
        ),
        ("John three sixteen, sorry, seventeen", &["John 3:17"]),
        ("John 3:16, sorry, 4:12", &["John 4:12"]),
        ("John 3:16, sorry, four twelve", &["John 4:12"]),
        ("John 3:16, I mean Luke 4:18", &["Luke 4:18"]),
        (
            "Mark 1:1 and John 3:16, sorry, Luke 4:18",
            &["Mark 1:1", "Luke 4:18"],
        ),
        ("John 3:16. I'm sorry, my voice is going.", &["John 3:16"]),
        ("Don't put John three sixteen up yet", &["hold John 3:16"]),
        ("John 3:16, but not yet", &["hold John 3:16"]),
        ("Don't show John, give me Mark 4:38.", &["Mark 4:38"]),
        (
            "Don't show John 3:16, give me Mark 4:38.",
            &["hold John 3:16", "Mark 4:38"],
        ),
        (
            "We'll come to Romans eight twenty-eight later",
            &["defer Romans 8:28"],
        ),
        ("We read John 3:16 last week", &["mention John 3:16"]),
        (
            "Last week we looked at John 3:16 and today Romans 8:28",
            &["mention John 3:16", "Romans 8:28"],
        ),
        ("John 3:99", &[]),
        ("John 3 sixty", &["John 3:16"]),
        ("Let us sing the second verse", &[]),
        ("In the first chapter of his life", &[]),
        ("Do not be afraid", &[]),
        ("Put that up", &[]),
        ("We will read John 3:16", &["John 3:16"]),
    ] {
        let mut service = Service::default();
        assert_eq!(service.say(text), expected, "{text}");
        assert_eq!(
            service.wait(6),
            [""; 0],
            "{text}: nothing comes up by itself"
        );
    }
}

#[test]
fn a_reference_dictated_in_pieces_never_flashes_verse_one() {
    for pause in [0, 3, 7] {
        let mut service = Service::default();
        assert!(service.say("Second epistle of Paul to Timothy").is_empty());
        service.wait(pause);
        assert!(service.say("chapter one").is_empty());
        let meanwhile = service.wait(pause);
        assert!(
            meanwhile.is_empty() || meanwhile == ["suggest 2 Timothy 1:1"],
            "{meanwhile:?}"
        );
        assert_eq!(service.say("pick it from seven"), ["2 Timothy 1:7"]);
    }
    let mut service = Service::default();
    service.say("Romans eight");
    assert_eq!(
        service.say("twenty-eight down to thirty"),
        ["Romans 8:28-30"]
    );
}

#[test]
fn asking_now_does_not_wait_for_the_final() {
    for text in [
        "We are going to look at Romans 8:28",
        "We will read Romans 8:28",
        "We'll turn to Romans 8:28",
        "We read in Romans 8:28",
        "Give me Romans 8:28",
    ] {
        let mut service = Service::default();
        assert_eq!(service.interim(text), ["Romans 8:28"], "{text}");
        assert!(service.say(text).is_empty(), "{text}: once");
    }
    for text in ["We'll get to Romans 8:28", "We read Romans 8:28"] {
        assert!(Service::default().interim(text).is_empty(), "{text}");
    }
}

#[test]
fn a_held_verse_goes_up_once_when_released() {
    let mut service = Service::default();
    assert!(service.interim("Don't put John three sixteen").is_empty());
    service.say("Don't put John three sixteen up yet");
    let card = service.detector.take_withdrawn();
    assert!(card.is_empty());
    assert_eq!(service.say("Put it up now"), ["John 3:16"]);
    assert_eq!(
        service.detector.take_withdrawn().len(),
        1,
        "its card is replaced"
    );
    assert!(service.say("Put it up now").is_empty(), "used once");
    assert!(
        service.say("John 3:16").is_empty(),
        "a repeat stays a repeat"
    );
}

#[test]
fn a_hold_carries_over_the_pause() {
    for pieces in [
        &["Don't put", "John three sixteen up yet"][..],
        &["Don't show John", "three sixteen"],
        &["Don't show John", "chapter three", "verse sixteen"],
        &["Don't", "put John three sixteen up yet"],
    ] {
        let mut service = Service::default();
        let mut heard = Vec::new();
        for piece in pieces {
            let words: Vec<&str> = piece.split(' ').collect();
            for n in 1..=words.len() {
                assert!(
                    service.interim(&words[..n].join(" ")).is_empty(),
                    "{pieces:?}"
                );
            }
            heard.extend(service.say(piece));
        }
        // "Don't | put John 3:16": the hold still applies.
        assert_eq!(heard, ["hold John 3:16"], "{pieces:?}");
        assert!(service.wait(6).is_empty());
        assert_eq!(service.say("Put it up now"), ["John 3:16"], "{pieces:?}");
    }
}

#[test]
fn a_held_verse_expires_and_gives_way() {
    let hold = |service: &mut Service| service.say("Don't put John 3:16 up yet");
    let mut service = Service::default();
    hold(&mut service);
    service.now += 120_000 - 100;
    assert_eq!(service.say("Put it up now"), ["John 3:16"], "just in time");
    let mut service = Service::default();
    hold(&mut service);
    service.now += 120_000;
    service.say("Good morning church");
    assert!(service.detector.model_context().pending.is_none());
    assert_eq!(service.detector.take_withdrawn().len(), 1);
    assert!(service.say("Put it up now").is_empty(), "just too late");

    let mut service = Service::default();
    hold(&mut service);
    service.say("Turn to Luke 4:18");
    assert!(service.say("Put it up now").is_empty(), "a new passage");

    let mut service = Service::default();
    hold(&mut service);
    service.detector.operator_took_over();
    assert!(service.say("Put it up now").is_empty(), "the operator");

    let mut service = Service::default();
    service.say("Don't put John 3:16 or Luke 4:18 up yet");
    assert!(service.say("Put it up now").is_empty(), "which one?");
}

#[test]
fn a_deferred_verse_waits_for_an_explicit_return() {
    let mut service = Service::default();
    service.say("Turn to Luke chapter 1 verse 57");
    assert!(
        service
            .interim("We'll come to Romans eight twenty-eight")
            .is_empty()
    );
    assert_eq!(
        service.say("We'll come to Romans eight twenty-eight later"),
        ["defer Romans 8:28"]
    );
    assert_eq!(service.detector.memory().readings().len(), 1);
    assert!(service.say("Put it up now").is_empty(), "never promoted");
    assert_eq!(service.say("Look at verse 58"), ["Luke 1:58"]);
    service.wait(60);
    assert_eq!(service.say("Let's go back to Romans"), ["Romans 8:28"]);
}

#[test]
fn an_explicit_request_is_not_swallowed_by_a_hold_or_deferral() {
    for first in [
        "Don't put John 3:16 up yet",
        "We'll come to John 3:16 later",
        "We read John 3:16 last week",
    ] {
        let mut service = Service::default();
        service.say(first);
        assert_eq!(service.say("John 3:16"), ["John 3:16"], "{first}");
    }
}

#[test]
fn waiting_reaches_a_request_already_made() {
    for text in ["Hold on.", "Not yet.", "Don't put that up yet."] {
        let mut service = Service::default();
        service.say("John 3:16");
        assert!(!service.detector.take_stand_down());
        assert!(service.say(text).is_empty());
        assert!(service.detector.take_stand_down(), "{text}");
        assert_eq!(service.say("Put it up now"), ["John 3:16"], "{text}");
    }
}

#[test]
fn a_correction_in_the_next_breath_replaces_the_verse() {
    let mut service = Service::default();
    service.say("John 3:16");
    assert_eq!(service.say("Sorry, seventeen."), ["John 3:17"]);
    assert_eq!(service.detector.take_withdrawn().len(), 1);
    assert_eq!(service.say("I mean, 4:12"), ["John 4:12"]);

    let mut service = Service::default();
    service.say("John 3:16");
    service.detector.operator_took_over();
    assert!(service.say("Sorry, seventeen.").is_empty());
}

#[test]
fn the_final_replaces_what_live_speech_sounded_like() {
    let mut service = Service::default();
    assert_eq!(service.interim("Romans 8:28"), ["Romans 8:28"]);
    assert_eq!(service.say("Romans 8:38"), ["Romans 8:38"]);
    assert_eq!(service.detector.take_withdrawn().len(), 1);
    assert_eq!(service.say("Romans 8:28"), ["Romans 8:28"], "free again");

    let mut service = Service::default();
    service.interim("John three sixteen");
    service.say("John three sixty");
    assert!(service.detector.take_withdrawn().is_empty(), "same verse");

    let mut service = Service::default();
    service.interim("Mark 4:38");
    service.say("The market was full");
    assert_eq!(service.detector.take_withdrawn().len(), 1);
    assert!(service.detector.memory().newest().is_none());
}

#[test]
fn a_resumed_reading_keeps_its_place_and_translation() {
    let cite = |book, chapter, verse| ExplicitCitation::placed(book, chapter, verse, None);
    let mut service = Service::default();
    service.say("Turn to Romans 8:28");
    for (reference, translation) in [
        (cite("Romans", 8.0, 28.0), "KJV"),
        (cite("Romans", 8.0, 27.0), "AMP"),
    ] {
        service
            .detector
            .note_shown(&reference, Some(translation), service.now);
    }
    service.say("John 3:16");
    service
        .detector
        .note_shown(&cite("John", 3.0, 16.0), Some("KJV"), service.now);
    let found = service.hear(TranscriptKind::Final, "Back to where we stopped in Romans");
    assert_eq!(name(&found[0].reference), "Romans 8:27");
    assert_eq!(found[0].translations, ["AMP"]);
}

#[test]
fn a_reconnect_drops_fragments_and_keeps_readings() {
    let mut service = Service::default();
    service.say("Turn to Luke 1:57");
    service.say("Romans chapter eight");
    service.now += 100;
    let found = service.detector.process(TranscriptEvent {
        at_ms: service.now,
        kind: TranscriptKind::Final,
        text: "twenty-eight",
        audio_epoch: Some(2),
    });
    assert!(found.is_empty());
    assert!(service.wait(6).is_empty());
    assert_eq!(service.detector.memory().newest().unwrap().book, "Luke");
}

#[test]
fn narration_moves_nothing_during_a_reading() {
    let mut service = Service::default();
    service.say("Turn to Romans 8:28");
    for text in [
        "There were twenty-eight people here last week",
        "Do not be afraid",
        "He will come again later",
        "Jesus was asleep in the boat",
        "I'm sorry, two minutes",
    ] {
        assert!(service.say(text).is_empty(), "{text}");
    }
    assert!(service.wait(6).is_empty());
    assert_eq!(service.detector.memory().newest().unwrap().last_shown, 28.0);
}

#[test]
fn a_correction_lasts_no_longer_than_itself() {
    let mut service = Service::default();
    service.say("John 3:16");
    assert_eq!(service.say("Sorry, seventeen."), ["John 3:17"]);
    service.say("Turn to Luke 4:18");
    assert_eq!(
        service.say("John 3:16"),
        ["John 3:16"],
        "asked for outright"
    );
}

#[test]
fn switched_off_it_only_reads_references() {
    let mut service = Service::default();
    service.say("Don't put John 3:16 up yet");
    service.detector.set_context_aware(false);
    assert!(service.say("Put it up now").is_empty());
    assert_eq!(service.say("Don't put Mark 4:38 up yet"), ["Mark 4:38"]);
}

#[test]
fn reconnect_retires_unfinished_work_before_firing_due_timers() {
    let mut s = Service::default();
    s.say("Romans chapter eight");
    let due = s.detector.next_due_ms().unwrap();
    let generation = s.detector.generation();
    let found = s.detector.process(TranscriptEvent {
        at_ms: due + 1,
        kind: TranscriptKind::Final,
        text: "Good morning",
        audio_epoch: Some(2),
    });
    assert!(found.is_empty(), "{found:?}");
    assert_ne!(s.detector.generation(), generation);
}

#[test]
fn a_new_hold_cannot_release_the_old_verse() {
    for replacement in ["Don't show Luke", "Don't show John 3:16 or Luke 4:18"] {
        let mut s = Service::default();
        s.say("Don't show John 3:16");
        s.say(replacement);
        assert!(s.say("Put it up now").is_empty(), "{replacement}");
    }
}

#[test]
fn deferral_and_negative_instructions_keep_their_verb() {
    for (phrase, expected) in [
        ("We'll turn to Romans 8:28 later", "defer Romans 8:28"),
        ("We will go to Romans 8:28 later", "defer Romans 8:28"),
        ("Media, please don't put up John 3:16", "hold John 3:16"),
        (
            "Don't show First Corinthians 13:4 yet",
            "hold 1 Corinthians 13:4",
        ),
        (
            "Don't show 1 Corinthians 13:4 yet",
            "hold 1 Corinthians 13:4",
        ),
        ("Don't put up the book of John 3:16", "hold John 3:16"),
    ] {
        assert_eq!(Service::default().say(phrase), [expected], "{phrase}");
    }
}

#[test]
fn hold_keeps_the_numbered_book_across_a_pause() {
    let mut s = Service::default();
    assert!(s.say("Don't show 1 Corinthians").is_empty());
    assert_eq!(
        s.say("chapter thirteen verse four"),
        ["hold 1 Corinthians 13:4"]
    );
    assert_eq!(s.say("Put it up now"), ["1 Corinthians 13:4"]);
}

/// What one sermon got wrong, with the words as they were recognised.
#[test]
fn a_book_number_cut_off_by_a_pause_is_kept() {
    let mut s = Service::default();
    s.say("Then Psalm one went to Ezekiel,");
    s.wait(20);
    s.say("of the church. Please turn your bible with me to second");
    s.say("Chronicles chapter number eight");
    assert_eq!(s.wait(5), ["suggest 2 Chronicles 8:1"]);
    assert_eq!(
        s.say("verse 16, 17, and 18. It reads, and I quote,"),
        [
            "2 Chronicles 8:16",
            "2 Chronicles 8:17",
            "2 Chronicles 8:18"
        ]
    );
}

#[test]
fn a_half_heard_number_does_not_replace_the_verse() {
    let mut s = Service::default();
    assert_eq!(s.interim("In Numbers 33, 35 to 36,"), ["Numbers 33:35-36"]);
    s.say("In Numbers 33, 35 to 36,");
    assert!(s.interim("Numbers 33, 30").is_empty());
    assert!(s.say("Numbers 33, 35 to 36.").is_empty(), "already up");
    // One that did get through is put right by the final.
    assert_eq!(s.interim("Numbers 33, 31"), ["Numbers 33:31"]);
    assert_eq!(s.say("Numbers 33, 35 to 36."), ["Numbers 33:35-36"]);
    // A round number of its own still goes up at once.
    assert_eq!(s.interim("John 3:30"), ["John 3:30"]);
}

#[test]
fn a_range_is_heard_to_its_end() {
    let mut s = Service::default();
    assert_eq!(s.say("Acts seventeen one two five."), ["Acts 17:1-5"]);
    assert_eq!(s.say("Acts eighteen one two three."), ["Acts 18:1-3"]);
    s.say("First Kings twenty two");
    assert_eq!(s.say("48 to '49."), ["1 Kings 22:48-49"]);
    assert_eq!(s.say("Ephesians two eight to 10."), ["Ephesians 2:8-10"]);
}

#[test]
fn the_next_verse_follows_the_one_just_quoted() {
    let quoted = |s: &mut Service| {
        s.say("1 Kings 5:1");
        s.wait(60);
        let verse = ExplicitCitation::placed("Proverbs", 22.0, 6.0, None);
        s.detector.note_quoted(verse, s.now);
    };
    let asked = "What is the subject of training? Next verse, verse seven.";
    let mut s = Service::default();
    quoted(&mut s);
    assert_eq!(s.say(asked), ["Proverbs 22:7"]);
    // Another number, no such wording, or too long ago: not the quote's.
    for (wait, text) in [
        (0, "Next verse, verse nine."),
        (0, "Verse seven."),
        (40, asked),
    ] {
        let mut s = Service::default();
        quoted(&mut s);
        s.wait(wait);
        assert!(
            !s.say(text).iter().any(|v| v.starts_with("Proverbs")),
            "{text}"
        );
    }
}

#[test]
fn a_next_verse_that_does_not_follow_is_only_a_card() {
    let mut s = Service::default();
    s.say("2 Chronicles 8:16");
    s.wait(60);
    assert_eq!(
        s.say("Next verse, verse seven."),
        ["suggest 2 Chronicles 8:7"]
    );
    assert_eq!(s.say("Next verse, verse seventeen."), ["2 Chronicles 8:17"]);
}

#[test]
fn a_verse_of_act_seven_is_in_acts() {
    let mut s = Service::default();
    s.say("Hebrews 13:20");
    s.say("I think it's acts of the apostle chapter seven");
    s.wait(20);
    assert_eq!(s.say("Verse 17 of Act seven."), ["Acts 7:17"]);
    assert_eq!(
        Service::default().say("Verse 17 of Act seven."),
        ["Acts 7:17"]
    );
}

#[test]
fn a_chapter_by_itself_is_only_a_card() {
    for (text, card) in [
        (
            "The bible says in first Kings chapter number five,",
            "suggest 1 Kings 5:1",
        ),
        ("as we find in Mark chapter five", "suggest Mark 5:1"),
    ] {
        let mut s = Service::default();
        assert!(s.say(text).is_empty());
        assert_eq!(s.wait(6), [card]);
    }
}

#[test]
fn spoken_psalm_digits_are_a_chapter_before_a_verse_cue() {
    for chapter in 100..=150 {
        let line = format!("Psalm 1 {} {} verse 2", chapter / 10 % 10, chapter % 10);
        assert_eq!(
            Service::default().say(&line),
            [format!("Psalms {chapter}:2")],
            "{line}"
        );
    }
    assert_eq!(
        Service::default().say("Psalm one one nine verse five"),
        ["Psalms 119:5"]
    );
    for line in [
        "Psalm one zero five verse 37.",
        "Psalm 1 0 5 verse thirty seven.",
        "Psalms one oh five verse 37",
    ] {
        assert_eq!(Service::default().say(line), ["Psalms 105:37"], "{line}");
    }
    assert_eq!(
        Service::default().say("Psalm one verse five"),
        ["Psalms 1:5"]
    );
    assert!(
        Service::default()
            .say("There were one zero five people.")
            .is_empty()
    );
}

#[test]
fn reading_to_the_end_does_not_pick_up_numbers_from_the_commentary() {
    let mut s = Service::default();
    s.say("In Mark chapter five");
    assert_eq!(s.say("from verse one to the end,"), ["Mark 5:1-43"]);
    assert!(s.say("three outstanding miracles").is_empty());
    assert!(s.say("and three").is_empty());
    s.wait(50);
    s.say("Mark chapter five");
    assert_eq!(s.say("verse one to twenty"), ["Mark 5:1-20"]);
    assert!(s.say("Mark 5:1-20").is_empty());
    assert_eq!(
        Service::default().say("John chapter three verse thirty through the end of the chapter"),
        ["John 3:30-36"]
    );
}

#[test]
fn a_corrected_verse_is_available_when_requested_again() {
    let mut s = Service::default();
    s.say("Luke chapter one.");
    assert_eq!(s.say("Verse 57."), ["Luke 1:57"]);
    assert_eq!(s.say("No. Verse 56."), ["Luke 1:56"]);
    assert_eq!(s.say("Verse 57."), ["Luke 1:57"]);
}

#[test]
fn a_repeated_damaged_titus_range_needs_corroboration() {
    let mut s = Service::default();
    for line in ["titers", "to", "11 to 15.", "Ditrus two"] {
        assert!(s.say(line).is_empty(), "{line}");
    }
    assert_eq!(s.say("11 to 15."), ["suggest Titus 2:11-15"]);
    let mut s = Service::default();
    s.say("titers to 11 to 15.");
    assert!(s.say("Ditrus two 12 to 14.").is_empty());
    assert!(
        Service::default()
            .say("We measured titers to 11 to 15.")
            .is_empty()
    );
}

#[test]
fn sound_alikes_are_cards_across_books_and_never_confirm_themselves() {
    for (line, expected) in [
        ("Turn to Jenezis chapter one verse three", "Genesis 1:3"),
        ("Romanz eight verse twenty eight", "Romans 8:28"),
        ("Efesians 2:8-9", "Ephesians 2:8-9"),
        (
            "Second Korinthians chapter five verse seventeen",
            "2 Corinthians 5:17",
        ),
        ("First Timoty 2:4", "1 Timothy 2:4"),
        ("Revelashun chapter three verse twenty", "Revelation 3:20"),
    ] {
        let mut s = Service::default();
        assert!(s.interim(line).is_empty(), "{line}");
        let found = s.hear(TranscriptKind::Final, line);
        assert_eq!(
            show(found.clone()),
            [format!("suggest {expected}")],
            "{line}"
        );
        assert!(!found[0].displays() && found[0].ambiguous);
        assert!(s.wait(6).is_empty());
        assert_eq!(s.say(expected), [expected]);
    }
}

#[test]
fn weak_book_evidence_abstains() {
    for line in [
        "Korinthians 3:16",
        "Third Korinthians 3:16",
        "Romanz 8:99",
        "Romanz 8:9-5",
        "Romanz 8 28",
        "Romanz 8 28. Romanz 8 28.",
        "Romanz 8 28. Rumans 8 27.",
        "We measured titers to 11 to 15.",
        "The meeting starts at 8:28",
        "Room 3:16",
    ] {
        assert!(Service::default().say(line).is_empty(), "{line}");
    }
    let mut s = Service::default();
    s.say("Romanz 8 28.");
    s.wait(13);
    assert!(s.say("Rumans 8 28.").is_empty());
}

#[test]
fn a_sound_alike_does_not_redirect_the_reading() {
    let mut s = Service::default();
    assert_eq!(s.say("John 3:16"), ["John 3:16"]);
    assert!(
        s.interim("Romanz chapter eight verse twenty eight")
            .is_empty()
    );
    assert_eq!(
        s.say("Romanz chapter eight verse twenty eight"),
        ["suggest Romans 8:28"]
    );
    assert_eq!(s.say("Next verse, verse seventeen."), ["John 3:17"]);
    assert_eq!(s.say("Romanz 8 28. Rumans 8 28."), ["suggest Romans 8:28"]);
}

#[test]
fn damaged_split_chapter_never_borrows_the_previous_book() {
    let mut s = Service::default();
    s.say("John 3:16");
    assert!(s.interim("Romanz chapter eight verse").is_empty());
    assert!(s.say("Romanz chapter eight.").is_empty());
    assert!(s.interim("Verse twenty").is_empty());
    assert_eq!(s.say("Verse twenty eight"), ["suggest Romans 8:28"]);
    assert_eq!(s.say("Romans 8:28"), ["Romans 8:28"]);
}

#[test]
fn deliberate_return_inside_a_range_is_not_background_commentary() {
    let mut s = Service::default();
    s.say("Mark 5:35-42");
    s.say("Verse 34.");
    assert_eq!(s.say("Verse 35."), ["Mark 5:35"]);
    assert!(s.say("As verse 35 says").is_empty());
    assert_eq!(s.say("Verse 37 to 40."), ["Mark 5:37-40"]);
    assert_eq!(s.say("Give me verse 37 again."), ["Mark 5:37"]);
    assert!(s.say("He mentioned verse 37 again.").is_empty());
}

#[test]
fn restating_a_quoted_verse_refreshes_the_target_for_a_split_translation_request() {
    let mut s = Service::default();
    s.say("Exodus 12:42");
    s.wait(138);
    s.detector
        .note_quoted(ExplicitCitation::placed("Exodus", 12., 42., None), s.now);
    s.say("Verse 42,");
    s.say("give it to me");
    let found = s.hear(TranscriptKind::Final, "in the NIV.");
    assert_eq!(found.len(), 1);
    assert_eq!(name(&found[0].reference), "Exodus 12:42");
    assert_eq!(found[0].translations, ["NIV"]);
}

#[test]
fn start_from_inside_a_reading_after_an_aside() {
    let mut s = Service::default();
    s.say("First Samuel chapter one verses one to eighteen");
    s.wait(73);
    assert_eq!(s.say("Let me start from verse nine."), ["1 Samuel 1:9"]);
}

#[test]
fn selected_transcript_uses_context_only_for_relative_references() {
    use kairo_scripture::citation::review_query;
    assert_eq!(
        review_query("Verse thirty seven to forty.", Some("Mark 5:34")),
        "Mark 5:37-40"
    );
    assert_eq!(
        review_query(
            "Give me Romans eight verse twenty eight.",
            Some("Mark 5:34")
        ),
        "Romans 8:28"
    );
}

#[test]
fn returning_to_an_earlier_verse_changes_the_translation_target() {
    let mut s = Service::default();
    s.say("Exodus 12:42");
    s.say("Exodus 12:40");
    s.wait(55);
    s.say("Exodus twelve");
    s.wait(13);
    assert_eq!(s.say("Look at verse forty two"), ["Exodus 12:42"]);
    s.say("and look at");
    let found = s.hear(TranscriptKind::Final, "in your new King James version,");
    assert_eq!(found.len(), 1);
    assert_eq!(name(&found[0].reference), "Exodus 12:42");
}

/// Shapes the scenario sweep found unread: speech-to-text spellings, a bare
/// verse of a one-chapter book, the chapter named before its book, and an
/// ordinal verse after its chapter.
#[test]
fn less_common_shapes_resolve() {
    for (text, expected) in [
        ("Proverb 3:5", &["Proverbs 3:5"][..]),
        ("Number 6:24", &["Numbers 6:24"]),
        ("Philemon 6", &["Philemon 1:6"]),
        ("Jude 24", &["Jude 1:24"]),
        ("Jude 1 verse 24", &["Jude 1:24"]),
        ("Chapter 5 of Matthew, verse 3", &["Matthew 5:3"]),
        (
            "The book of Romans, chapter 12, the first verse",
            &["Romans 12:1"],
        ),
        ("We are number 5 on the list", &[]),
        ("Sing the second verse of chapter one", &[]),
    ] {
        assert_eq!(Service::default().say(text), expected, "{text}");
    }
}

#[test]
fn a_named_reference_after_dont_show_it_is_held() {
    let mut service = Service::default();
    assert_eq!(
        service.say("Don't put it on the screen yet, Romans 12:1"),
        ["hold Romans 12:1"]
    );
}

#[test]
fn spoken_book_variants_with_explicit_verse_cues() {
    for (text, expected) in [
        (
            "In Ecclesia chapter 11, verse 1 to 6.",
            "Ecclesiastes 11:1-6",
        ),
        (
            "Principle number two, Ecclesis 11, verse 2.",
            "Ecclesiastes 11:2",
        ),
        ("Ecclesiast chapter 3, verse 7.", "Ecclesiastes 3:7"),
        ("Number chapter 1 and verse 5.", "Numbers 1:5"),
        ("Isaiah 1.8", "Isaiah 1:8"),
        ("Let's go to 1 Samuel 7.12.", "1 Samuel 7:12"),
        ("Song of Solomon 2.4", "Song of Solomon 2:4"),
        (
            "In Revelation chapter 3, I believe from verse 15 and 16.",
            "Revelation 3:15-16",
        ),
    ] {
        assert_eq!(Service::default().say(text), [expected], "{text}");
    }
}

#[test]
fn spoken_book_change_overrides_previous_chapter() {
    let mut service = Service::default();
    service.say("Genesis 21:8");
    assert_eq!(
        service.say("You remember Junah chapter 4, 1 to 11, you can write it down."),
        ["Jonah 4:1-11"]
    );
}

#[test]
fn ordinary_numbers_and_ambiguous_digits_do_not_become_verses() {
    for text in [
        "Number 5 is next",
        "Hymn number 5 verse 2.",
        "Ecclesia 2026",
        "Ecclesiastes 113A",
        "Ezra 9126",
        "Junah 4 years ago",
        "The numbers 1.5 million and 2.5 percent",
        "It rose by 1.8",
    ] {
        assert!(Service::default().say(text).is_empty(), "{text}");
    }
}

#[test]
fn fresh_calls_return_inside_the_cache_window() {
    let mut s = Service::default();
    assert_eq!(s.interim("John 3:16"), ["John 3:16"]);
    assert!(s.say("John 3:16").is_empty());
    assert!(s.say("John 3:16").is_empty());
    assert_eq!(s.say("Romans 8:1"), ["Romans 8:1"]);
    assert!(s.interim("John 3:16").is_empty());
    assert_eq!(s.say("John 3:16"), ["John 3:16"]);
    assert_eq!(s.say("Go back to John 3:16"), ["John 3:16"]);
    s.wait(15);
    assert_eq!(s.say("John 3:16"), ["John 3:16"]);
}

#[test]
fn commentary_does_not_promote_a_cached_passage() {
    let mut s = Service::default();
    assert_eq!(s.say("John 3:16"), ["John 3:16"]);
    s.wait(20);
    assert!(
        s.say("The text of scripture quoted John 3:16 is quoted out of context.")
            .is_empty()
    );
    assert!(s.say("Not John 3:16.").is_empty());
    assert_eq!(s.say("Read John 3:16 again."), ["John 3:16"]);
    assert_eq!(s.say("Give me John 3:16."), ["John 3:16"]);
}

#[test]
fn packed_ranges_need_valid_endpoints_and_a_final() {
    let mut s = Service::default();
    assert!(s.interim("Romans 8, 1213").is_empty());
    assert_eq!(s.say("Romans 8, 1213."), ["Romans 8:12-13"]);
    assert_eq!(s.say("Luke 5, 326."), ["Luke 5:3-6"]);
    assert_eq!(s.say("John 12326."), ["John 12:3-6"]);
    assert_eq!(s.say("Acts 4, 12215."), ["Acts 4:12-15"]);
    assert!(s.say("Romans 8, 2026.").is_empty());
    assert!(s.say("John 3, 928.").is_empty());
    assert!(s.say("Romans 8, 3940.").is_empty());
}

#[test]
fn a_book_at_the_end_of_speech_needs_a_chapter_and_verse_after_the_pause() {
    let mut s = Service::default();
    assert!(
        s.say("Let's take our reading today from Romans.")
            .is_empty()
    );
    assert_eq!(s.say("8, 14 to 16."), ["Romans 8:14-16"]);
    s.say("Let's take our reading today from Luke.");
    assert!(s.say("12 people came.").is_empty());
    s.wait(20);
    assert!(s.say("3, 4 to 5.").is_empty());
}

#[test]
fn repeated_chapter_before_a_delayed_verse() {
    let mut s = Service::default();
    assert_eq!(
        s.say("In Acts chapter 10, Acts chapter 10, I'm reading from verse 12."),
        ["Acts 10:12"]
    );
    assert_eq!(
        s.say("Romans chapter 8, Romans chapter 8, we will begin here from verse 15."),
        ["Romans 8:15"]
    );
}

#[test]
fn valid_endpoints_in_the_store_are_reachable() {
    let mut s = Service::default();
    assert_eq!(s.say("Matthew 22:42-46"), ["Matthew 22:42-46"]);
    assert_eq!(s.say("Mark 8:38"), ["Mark 8:38"]);
    assert!(s.say("Mark 8:39").is_empty());
}

#[test]
fn a_negative_statement_does_not_hold_the_next_request() {
    let mut s = Service::default();
    s.say("They don't.");
    assert_eq!(s.say("Read Romans 8:1-3."), ["Romans 8:1-3"]);
    s.say("Don't.");
    assert_eq!(s.say("Show John 1:5."), ["hold John 1:5"]);
}

#[test]
fn a_specific_verse_can_follow_a_broader_reading() {
    let mut s = Service::default();
    s.say("Romans 12:1-12.");
    s.wait(15);
    assert_eq!(
        s.say("And Romans 1210 concludes the thought."),
        ["Romans 12:10"]
    );
    s.say("Acts 10:1-20.");
    s.wait(10);
    assert_eq!(s.say("We find the answer in Acts 10:12."), ["Acts 10:12"]);
}

#[test]
fn unfinished_verse_numbers_wait_for_resolution() {
    let mut s = Service::default();
    assert!(s.interim("Look at Acts chapter 10 and verse 2.").is_empty());
    assert!(
        s.interim("Look at Acts chapter 10 and verse 2 23")
            .is_empty()
    );
    assert_eq!(
        s.say("Look at Acts chapter 10 and verse 23."),
        ["Acts 10:23"]
    );
    assert_eq!(
        s.interim("Luke chapter 8 verse 5, a sower went out"),
        ["Luke 8:5"]
    );
}

#[test]
fn a_return_in_running_speech_survives_an_intervening_reading() {
    let mut s = Service::default();
    s.say("Acts 10:12-13");
    s.say("James 1:3");
    assert_eq!(
        s.say("When he spoke about this, he said in Acts 10, 12 and 13, he says that"),
        ["Acts 10:12-13"]
    );
}

#[test]
fn repeated_numbered_book_does_not_supply_a_verse() {
    let mut s = Service::default();
    assert!(s.interim("1 Timothy chapter 3, 1 Timothy").is_empty());
    assert_eq!(
        s.say("1 Timothy chapter 3, 1 Timothy 3, from verse 5 and 6."),
        ["1 Timothy 3:5-6"]
    );
}

#[test]
fn a_corrected_book_needs_a_settled_verse() {
    let mut s = Service::default();
    assert!(s.interim("Acts chapter 10, sorry, Luke 10, 12.").is_empty());
    assert_eq!(
        s.say("Acts chapter 10, sorry, Luke 10, 13."),
        ["Luke 10:13"]
    );
}
