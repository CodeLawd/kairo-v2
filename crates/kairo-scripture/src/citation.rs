//! The deterministic citation parser from Electron's scripture detector.

use std::{borrow::Cow, sync::LazyLock};

use fancy_regex::{Captures, Regex};
use kairo_domain::js::{is_whitespace, string_to_number};

use crate::verse_bounds::is_valid_scripture_reference;

/// One citation pattern compiled twice. JavaScript's `\b` is ASCII-only;
/// spelled with lookaround it forces fancy-regex's backtracking engine. On
/// ASCII text Unicode `\b` gives the same answer, so ASCII text (nearly every
/// transcript) uses that compile and only other text pays for lookaround.
struct Pattern {
    ascii: Regex,
    any: Regex,
}

impl Pattern {
    fn new(source: &str) -> Self {
        let base = source
            .to_ascii_lowercase()
            .replace(r"\d", "[0-9]")
            .replace(
                r"\s",
                r"(?u:[\x09-\x0D\x20\u{00A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}])",
            );
        let ascii_boundary = base.replace(
            r"\b",
            r"(?:(?<![a-z0-9_])(?=[a-z0-9_])|(?<=[a-z0-9_])(?![a-z0-9_]))",
        );
        Self {
            ascii: Regex::new(&base).expect("valid citation pattern"),
            any: Regex::new(&ascii_boundary).expect("valid citation pattern"),
        }
    }

    fn on(&self, text: &str) -> &Regex {
        if text.is_ascii() {
            &self.ascii
        } else {
            &self.any
        }
    }

    fn try_replacen<'t, R: fancy_regex::Replacer>(
        &self,
        text: &'t str,
        limit: usize,
        rep: R,
    ) -> fancy_regex::Result<Cow<'t, str>> {
        self.on(text).try_replacen(text, limit, rep)
    }

    fn is_match(&self, text: &str) -> fancy_regex::Result<bool> {
        self.on(text).is_match(text)
    }

    fn find<'t>(&self, text: &'t str) -> fancy_regex::Result<Option<fancy_regex::Match<'t>>> {
        self.on(text).find(text)
    }

    fn captures<'t>(&self, text: &'t str) -> fancy_regex::Result<Option<Captures<'t, str>>> {
        self.on(text).captures(text)
    }

    fn captures_from_pos<'t>(
        &self,
        text: &'t str,
        pos: usize,
    ) -> fancy_regex::Result<Option<Captures<'t, str>>> {
        self.on(text).captures_from_pos(text, pos)
    }
}

macro_rules! pattern {
    ($pattern:expr) => {
        LazyLock::new(|| Pattern::new($pattern))
    };
}
const CANONICAL_BOOKS: &[(&str, &str)] = &[
    ("genesis", "Genesis"),
    ("gen", "Genesis"),
    ("gn", "Genesis"),
    ("exodus", "Exodus"),
    ("exod", "Exodus"),
    ("ex", "Exodus"),
    ("leviticus", "Leviticus"),
    ("lev", "Leviticus"),
    ("numbers", "Numbers"),
    ("num", "Numbers"),
    ("nu", "Numbers"),
    ("deuteronomy", "Deuteronomy"),
    ("deut", "Deuteronomy"),
    ("dt", "Deuteronomy"),
    ("joshua", "Joshua"),
    ("josh", "Joshua"),
    ("judges", "Judges"),
    ("judg", "Judges"),
    ("jdg", "Judges"),
    ("ruth", "Ruth"),
    ("1 samuel", "1 Samuel"),
    ("1sam", "1 Samuel"),
    ("1sa", "1 Samuel"),
    ("1 sam", "1 Samuel"),
    ("2 samuel", "2 Samuel"),
    ("2sam", "2 Samuel"),
    ("2sa", "2 Samuel"),
    ("2 sam", "2 Samuel"),
    ("1 kings", "1 Kings"),
    ("1kgs", "1 Kings"),
    ("1ki", "1 Kings"),
    ("1 king", "1 Kings"),
    ("2 kings", "2 Kings"),
    ("2kgs", "2 Kings"),
    ("2ki", "2 Kings"),
    ("2 king", "2 Kings"),
    ("1 chronicles", "1 Chronicles"),
    ("1chr", "1 Chronicles"),
    ("1 chr", "1 Chronicles"),
    ("2 chronicles", "2 Chronicles"),
    ("2chr", "2 Chronicles"),
    ("2 chr", "2 Chronicles"),
    ("ezra", "Ezra"),
    ("nehemiah", "Nehemiah"),
    ("neh", "Nehemiah"),
    ("esther", "Esther"),
    ("esth", "Esther"),
    ("job", "Job"),
    ("psalms", "Psalms"),
    ("psalm", "Psalms"),
    ("ps", "Psalms"),
    ("psa", "Psalms"),
    ("proverbs", "Proverbs"),
    ("prov", "Proverbs"),
    ("pro", "Proverbs"),
    ("prv", "Proverbs"),
    ("ecclesiastes", "Ecclesiastes"),
    ("eccl", "Ecclesiastes"),
    ("ecc", "Ecclesiastes"),
    ("song of solomon", "Song of Solomon"),
    ("song", "Song of Solomon"),
    ("sos", "Song of Solomon"),
    ("isaiah", "Isaiah"),
    ("isa", "Isaiah"),
    ("jeremiah", "Jeremiah"),
    ("jer", "Jeremiah"),
    ("lamentations", "Lamentations"),
    ("lam", "Lamentations"),
    ("ezekiel", "Ezekiel"),
    ("ezek", "Ezekiel"),
    ("eze", "Ezekiel"),
    ("daniel", "Daniel"),
    ("dan", "Daniel"),
    ("hosea", "Hosea"),
    ("hos", "Hosea"),
    ("joel", "Joel"),
    ("amos", "Amos"),
    ("obadiah", "Obadiah"),
    ("obad", "Obadiah"),
    ("ob", "Obadiah"),
    ("jonah", "Jonah"),
    ("jon", "Jonah"),
    ("micah", "Micah"),
    ("mic", "Micah"),
    ("nahum", "Nahum"),
    ("nah", "Nahum"),
    ("habakkuk", "Habakkuk"),
    ("hab", "Habakkuk"),
    ("zephaniah", "Zephaniah"),
    ("zeph", "Zephaniah"),
    ("zep", "Zephaniah"),
    ("haggai", "Haggai"),
    ("hag", "Haggai"),
    ("zechariah", "Zechariah"),
    ("zech", "Zechariah"),
    ("zec", "Zechariah"),
    ("malachi", "Malachi"),
    ("mal", "Malachi"),
    ("matthew", "Matthew"),
    ("matt", "Matthew"),
    ("mt", "Matthew"),
    ("mark", "Mark"),
    ("mk", "Mark"),
    ("mrk", "Mark"),
    ("luke", "Luke"),
    ("lk", "Luke"),
    ("luk", "Luke"),
    ("john", "John"),
    ("jn", "John"),
    ("jhn", "John"),
    ("acts", "Acts"),
    ("romans", "Romans"),
    ("rom", "Romans"),
    ("1 corinthians", "1 Corinthians"),
    ("1cor", "1 Corinthians"),
    ("1co", "1 Corinthians"),
    ("1 cor", "1 Corinthians"),
    ("2 corinthians", "2 Corinthians"),
    ("2cor", "2 Corinthians"),
    ("2co", "2 Corinthians"),
    ("2 cor", "2 Corinthians"),
    ("galatians", "Galatians"),
    ("gal", "Galatians"),
    ("ephesians", "Ephesians"),
    ("eph", "Ephesians"),
    ("philippians", "Philippians"),
    ("phil", "Philippians"),
    ("php", "Philippians"),
    ("colossians", "Colossians"),
    ("col", "Colossians"),
    ("1 thessalonians", "1 Thessalonians"),
    ("1thess", "1 Thessalonians"),
    ("1th", "1 Thessalonians"),
    ("1 thess", "1 Thessalonians"),
    ("2 thessalonians", "2 Thessalonians"),
    ("2thess", "2 Thessalonians"),
    ("2th", "2 Thessalonians"),
    ("2 thess", "2 Thessalonians"),
    ("1 timothy", "1 Timothy"),
    ("1tim", "1 Timothy"),
    ("1ti", "1 Timothy"),
    ("1 tim", "1 Timothy"),
    ("2 timothy", "2 Timothy"),
    ("2tim", "2 Timothy"),
    ("2ti", "2 Timothy"),
    ("2 tim", "2 Timothy"),
    ("titus", "Titus"),
    ("tit", "Titus"),
    ("philemon", "Philemon"),
    ("phlm", "Philemon"),
    ("phm", "Philemon"),
    ("hebrews", "Hebrews"),
    ("heb", "Hebrews"),
    ("james", "James"),
    ("jas", "James"),
    ("1 peter", "1 Peter"),
    ("1pet", "1 Peter"),
    ("1pe", "1 Peter"),
    ("1 pet", "1 Peter"),
    ("2 peter", "2 Peter"),
    ("2pet", "2 Peter"),
    ("2pe", "2 Peter"),
    ("2 pet", "2 Peter"),
    ("1 john", "1 John"),
    ("1jn", "1 John"),
    ("2 john", "2 John"),
    ("2jn", "2 John"),
    ("3 john", "3 John"),
    ("3jn", "3 John"),
    ("jude", "Jude"),
    ("revelation", "Revelation"),
    ("rev", "Revelation"),
    ("rv", "Revelation"),
    ("revelations", "Revelation"),
];
const NUMBER_WORDS: &[(&str, u32)] = &[
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
];
static CORRUPTED_CITATION_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:song of solomon|1 thessalonians|2 thessalonians|1 corinthians|2 corinthians|1 chronicles|2 chronicles|ecclesiastes|lamentations|deuteronomy|philippians|revelations|colossians|revelation|leviticus|zephaniah|zechariah|galatians|ephesians|1 timothy|2 timothy|1 samuel|2 samuel|nehemiah|proverbs|jeremiah|habakkuk|philemon|genesis|numbers|1 kings|2 kings|ezekiel|obadiah|malachi|matthew|1 thess|2 thess|hebrews|1 peter|2 peter|exodus|joshua|judges|1 king|2 king|esther|psalms|isaiah|daniel|haggai|romans|1thess|2thess|1 john|2 john|3 john|1 sam|2 sam|1 chr|2 chr|psalm|hosea|jonah|micah|nahum|1 cor|2 cor|1 tim|2 tim|titus|james|1 pet|2 pet|exod|deut|josh|judg|ruth|1sam|2sam|1kgs|2kgs|1chr|2chr|ezra|esth|prov|eccl|song|ezek|joel|amos|obad|zeph|zech|matt|mark|luke|john|acts|1cor|2cor|phil|1tim|2tim|phlm|1pet|2pet|jude|gen|lev|num|jdg|1sa|2sa|1ki|2ki|neh|job|psa|pro|prv|ecc|sos|isa|jer|lam|eze|dan|hos|jon|mic|nah|hab|zep|hag|zec|mal|mrk|luk|jhn|rom|1co|2co|gal|eph|php|col|1th|2th|1ti|2ti|tit|phm|heb|jas|1pe|2pe|1jn|2jn|3jn|rev|gn|ex|nu|dt|ps|ob|mt|mk|lk|jn|rv)\b\s+(?:chapter\s+)?(?=[a-z0-9]*[a-z])(?=[a-z0-9]*\d)[a-z0-9]+\b)"
);
static CITATION_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b((?:Gen(?:esis)?|Exo(?:dus)?|Lev(?:iticus)?|Num(?:bers)?|Deut(?:eronomy)?|Josh(?:ua)?|Judg(?:es)?|Ruth|1\s*Sam(?:uel)?|2\s*Sam(?:uel)?|1\s*Kings?|2\s*Kings?|1\s*Chr(?:onicles)?|2\s*Chr(?:onicles)?|Ezra|Neh(?:emiah)?|Esth(?:er)?|Job|Psa?(?:lms?)?|Prov(?:erbs)?|Eccl(?:esiastes)?|Song(?:\s+of\s+Solomon)?|Isa(?:iah)?|Jer(?:emiah)?|Lam(?:entations)?|Eze(?:kiel)?|Dan(?:iel)?|Hos(?:ea)?|Joel|Amos|Obad(?:iah)?|Jon(?:ah)?|Mic(?:ah)?|Nah(?:um)?|Hab(?:akkuk)?|Zeph(?:aniah)?|Hag(?:gai)?|Zech(?:ariah)?|Mal(?:achi)?|Matt(?:hew)?|Mark|Luke|John|Acts|Rom(?:ans)?|1\s*Cor(?:inthians)?|2\s*Cor(?:inthians)?|Gal(?:atians)?|Eph(?:esians)?|Phil(?:ippians)?|Col(?:ossians)?|1\s*Thess?(?:alonians)?|2\s*Thess?(?:alonians)?|1\s*Tim(?:othy)?|2\s*Tim(?:othy)?|Tit(?:us)?|Phlm|Philemon|Heb(?:rews)?|Jas|James|1\s*Pet(?:er)?|2\s*Pet(?:er)?|1\s*Jn|1\s*John|2\s*Jn|2\s*John|3\s*Jn|3\s*John|Jude|Rev(?:elation)?s?))\b(?:,(?=\s*(?:chapter\s+)?\d+\s*[:,\s]\s*(?:verses?\s+)?\d+))?\s*(?:chapter\s+)?(\d+)\b(?:\s+\2(?=\s+(?:verses?\s+)?\d+\s*(?:-|thru|through|(?:going\s+|up\s+)?to|and)))?(?:\s*[:,\s]\s*(?:verses?\s+)?(\d+)(?:(\s*,\s*|\s*(?:-|thru|through|(?:going\s+|up\s+)?to|and)\s*|\s+)(\d+))?)?)"
);
static SINGLE_NUMBER_WORD_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b)"
);
// A repeated chapter anchors a short interruption before the verse cue.
// Do not bridge sentence boundaries, other numbers or a change of chapter.
static REPEATED_CHAPTER: LazyLock<Pattern> =
    pattern!(r"\b((?:[1-3] )?[a-z]+ chapter \d+),? +\1,? +(?:[a-z']+ +){1,5}from +(verses? +\d+)");
static VERSE_LEAD_IN_RE: LazyLock<Pattern> = pattern!(
    r"(?:(?:[,.;]\s*|\s+)(?:(?:and|so|now|okay|ok|i\s+believe),?\s+)?(?:(?:let's|let\s+us|we(?:'ll|\s+will|\s+shall|\s+are\s+going\s+to)?|i\s+want\s+us\s+to)\s+)?(?:(?:begin|start)(?:ning|ing)?\s+(?:to\s+)?)?(?:(?:look(?:ing)?\s+at|read(?:ing)?|go(?:ing)?\s+to|turn(?:ing)?\s+to|see)\s+)?(?:(?:the\s+bible|it|he|she|paul|jesus|scripture)\s+(?:says|said)\s+)?(?:(?:at|from|with|in|on)\s+)?(?=verses?\s+\d))"
);
static VERSUS_BETWEEN_NUMBERS_RE: LazyLock<Pattern> = pattern!(r"(?:(\d+[,.]?\s+)versus(?=\s+\d))");
static DICTATED_CITATION_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b((?:Gen(?:esis)?|Exo(?:dus)?|Lev(?:iticus)?|Num(?:bers)?|Deut(?:eronomy)?|Josh(?:ua)?|Judg(?:es)?|Ruth|1\s*Sam(?:uel)?|2\s*Sam(?:uel)?|1\s*Kings?|2\s*Kings?|1\s*Chr(?:onicles)?|2\s*Chr(?:onicles)?|Ezra|Neh(?:emiah)?|Esth(?:er)?|Job|Psa?(?:lms?)?|Prov(?:erbs)?|Eccl(?:esiastes)?|Song(?:\s+of\s+Solomon)?|Isa(?:iah)?|Jer(?:emiah)?|Lam(?:entations)?|Eze(?:kiel)?|Dan(?:iel)?|Hos(?:ea)?|Joel|Amos|Obad(?:iah)?|Jon(?:ah)?|Mic(?:ah)?|Nah(?:um)?|Hab(?:akkuk)?|Zeph(?:aniah)?|Hag(?:gai)?|Zech(?:ariah)?|Mal(?:achi)?|Matt(?:hew)?|Mark|Luke|John|Acts|Rom(?:ans)?|1\s*Cor(?:inthians)?|2\s*Cor(?:inthians)?|Gal(?:atians)?|Eph(?:esians)?|Phil(?:ippians)?|Col(?:ossians)?|1\s*Thess?(?:alonians)?|2\s*Thess?(?:alonians)?|1\s*Tim(?:othy)?|2\s*Tim(?:othy)?|Tit(?:us)?|Phlm|Philemon|Heb(?:rews)?|Jas|James|1\s*Pet(?:er)?|2\s*Pet(?:er)?|1\s*Jn|1\s*John|2\s*Jn|2\s*John|3\s*Jn|3\s*John|Jude|Rev(?:elation)?s?))\.\s+(\d+)\.?\s+(\d+)\b)"
);
static SPOKEN_CHAPTER_VERSE_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b((?:Gen(?:esis)?|Exo(?:dus)?|Lev(?:iticus)?|Num(?:bers)?|Deut(?:eronomy)?|Josh(?:ua)?|Judg(?:es)?|Ruth|1\s*Sam(?:uel)?|2\s*Sam(?:uel)?|1\s*Kings?|2\s*Kings?|1\s*Chr(?:onicles)?|2\s*Chr(?:onicles)?|Ezra|Neh(?:emiah)?|Esth(?:er)?|Job|Psa?(?:lms?)?|Prov(?:erbs)?|Eccl(?:esiastes)?|Song(?:\s+of\s+Solomon)?|Isa(?:iah)?|Jer(?:emiah)?|Lam(?:entations)?|Eze(?:kiel)?|Dan(?:iel)?|Hos(?:ea)?|Joel|Amos|Obad(?:iah)?|Jon(?:ah)?|Mic(?:ah)?|Nah(?:um)?|Hab(?:akkuk)?|Zeph(?:aniah)?|Hag(?:gai)?|Zech(?:ariah)?|Mal(?:achi)?|Matt(?:hew)?|Mark|Luke|John|Acts|Rom(?:ans)?|1\s*Cor(?:inthians)?|2\s*Cor(?:inthians)?|Gal(?:atians)?|Eph(?:esians)?|Phil(?:ippians)?|Col(?:ossians)?|1\s*Thess?(?:alonians)?|2\s*Thess?(?:alonians)?|1\s*Tim(?:othy)?|2\s*Tim(?:othy)?|Tit(?:us)?|Phlm|Philemon|Heb(?:rews)?|Jas|James|1\s*Pet(?:er)?|2\s*Pet(?:er)?|1\s*Jn|1\s*John|2\s*Jn|2\s*John|3\s*Jn|3\s*John|Jude|Rev(?:elation)?s?))\s+(?:chapter\s+)?(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:-|\s)(one|two|three|four|five|six|seven|eight|nine)\b(?!\s+(?:verses?\b|\d|(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b)))"
);
static VERSE_OF_BOOK_RE: LazyLock<Pattern> = pattern!(
    r"(?:\bverses?\s+(\d+(?:\s*(?:-|(?:going\s+|up\s+)?to|through|thru|and)\s*\d+)?)\s+(?:of|in|from)\s+(?:the\s+book\s+of\s+)?((?:Gen(?:esis)?|Exo(?:dus)?|Lev(?:iticus)?|Num(?:bers)?|Deut(?:eronomy)?|Josh(?:ua)?|Judg(?:es)?|Ruth|1\s*Sam(?:uel)?|2\s*Sam(?:uel)?|1\s*Kings?|2\s*Kings?|1\s*Chr(?:onicles)?|2\s*Chr(?:onicles)?|Ezra|Neh(?:emiah)?|Esth(?:er)?|Job|Psa?(?:lms?)?|Prov(?:erbs)?|Eccl(?:esiastes)?|Song(?:\s+of\s+Solomon)?|Isa(?:iah)?|Jer(?:emiah)?|Lam(?:entations)?|Eze(?:kiel)?|Dan(?:iel)?|Hos(?:ea)?|Joel|Amos|Obad(?:iah)?|Jon(?:ah)?|Mic(?:ah)?|Nah(?:um)?|Hab(?:akkuk)?|Zeph(?:aniah)?|Hag(?:gai)?|Zech(?:ariah)?|Mal(?:achi)?|Matt(?:hew)?|Mark|Luke|John|Acts|Rom(?:ans)?|1\s*Cor(?:inthians)?|2\s*Cor(?:inthians)?|Gal(?:atians)?|Eph(?:esians)?|Phil(?:ippians)?|Col(?:ossians)?|1\s*Thess?(?:alonians)?|2\s*Thess?(?:alonians)?|1\s*Tim(?:othy)?|2\s*Tim(?:othy)?|Tit(?:us)?|Phlm|Philemon|Heb(?:rews)?|Jas|James|1\s*Pet(?:er)?|2\s*Pet(?:er)?|1\s*Jn|1\s*John|2\s*Jn|2\s*John|3\s*Jn|3\s*John|Jude|Rev(?:elation)?s?))\s+(?:chapter\s+)?(\d+)\b)"
);
/// "48 to '49": a verse heard as a year.
static YEAR_MARK: LazyLock<Pattern> = pattern!(r"(?:(?<![\w])['’‘](?=\d))");
/// "Acts 17 1 two 5" is 1 to 5.
static TWO_FOR_TO: LazyLock<Pattern> =
    pattern!(r"(?:\b([a-z]+\s+(?:chapter\s+)?\d+[:,\s]\s*(?:verses?\s+)?)(\d+)\s+2\s+(?=(\d+)\b))");
static FILLER_WORD_RE: LazyLock<Pattern> = pattern!(r"(?:[,.]?\s*\b(?:uh|um|uhm|erm|er)\b[,.]?)");
static POSSESSIVE_BEFORE_NUMBER_RE: LazyLock<Pattern> = pattern!(
    r"(?:['’]s(?=\s+(?:chapter\s+)?(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b))"
);
static PHILIPPIANS_MISSPELLING_RE: LazyLock<Pattern> =
    pattern!(r"(?:\b(?:phill?ipp?ians?|filipp?ians?)\b)");
static SONG_OF_SONGS_RE: LazyLock<Pattern> = pattern!(r"(?:\bsongs?\s+of\s+(?:songs|solomon)\b)");
static PSALMS_MISSPELLING_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:pslams?|salms?(?=\s+(?:chapter\s+)?(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b)))"
);
static PHILIPPINES_RE: LazyLock<Pattern> = pattern!(
    r"(?:\bphilippines(?=\s+(?:chapter\s+)?(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b))"
);
static SINGULAR_BOOK_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(roman|hebrew|galatian|ephesian|colossian|corinthian|thessalonian|proverb)(?=\s+(?:chapter\s+)?(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b))"
);
static ORDINAL_PREFIX_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(first|second|third|1st|2nd|3rd)\s+(?=(?:samuel|kings?|chronicles|corinthians|thessalonians|timothy|peter|john)\b))"
);
static ROMAN_PREFIX_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(i{1,3})\s+(?=(?:samuel|kings?|chronicles|corinthians|thessalonians|timothy|peter|john)(?=\s+(?:chapter\s+)?(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)\b)))"
);

static DASH: LazyLock<Pattern> = pattern!(r"[–—]");
static NUMBER_CUE: LazyLock<Pattern> = pattern!(r"(?:\b(chapter|verses?)\s+number\s+)");
static ACTS: LazyLock<Pattern> = pattern!(r"(?:\bacts\s+of\s+the\s+apostles?\b)");
/// "Verse 17 of Act seven".
static SINGULAR_ACTS: LazyLock<Pattern> = pattern!(
    r"(?:\bof\s+act(?=\s+(?:chapter\s+)?(?:\d|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty)))"
);
static MIXED_DIGIT_FIRST: LazyLock<Pattern> =
    pattern!(r"(?:\b([2-9])(one|two|three|four|five|six|seven|eight|nine)\b)");
static MIXED_WORD_FIRST: LazyLock<Pattern> =
    pattern!(r"(?:\b(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)([1-9])\b)");
// Only join dictated digits when the following verse cue disambiguates them.
static PSALM_DIGITS: LazyLock<Pattern> = pattern!(
    r"(?:\b(psalms?\s+(?:chapter\s+)?)1\s+(zero|oh|[0-5])\s+(zero|oh|[0-9])(?=[,.]?\s+verses?\s+\d))"
);
static PSALM_HUNDREDS: LazyLock<Pattern> = pattern!(
    r"(?:\b(psalms?)\s+one(?:\s+hundred(?:\s+and)?)?\s+(?:(ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen)|(twenty|thirty|forty|fifty)(?:(?:-|\s)(one|two|three|four|five|six|seven|eight|nine))?)\b)"
);
static COMPOUND: LazyLock<Pattern> = pattern!(
    r"(?:\b(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:-|\s)(one|two|three|four|five|six|seven|eight|nine)\b)"
);
static HUNDREDS: LazyLock<Pattern> = pattern!(r"(?:\b([1-9])\s+hundred(?:\s+and)?\s+(\d{1,2})\b)");
static ROUND_HUNDREDS: LazyLock<Pattern> = pattern!(r"(?:\b([1-9])\s+hundred\b)");
static ORDINAL_VERSE: LazyLock<Pattern> = pattern!(r"(?:\bthe\s+(\d+)(?:st|nd|rd|th)\s+verse\b)");
/// "Philemon 6" is verse 6; "Jude 1 verse 24" already names the chapter.
static SINGLE_CHAPTER: LazyLock<Pattern> = pattern!(
    r"(?:\b(jude|obadiah|philemon|2 john|3 john)\s+(?=verses?\s+\d+|\d+\b(?!\s*:|\s+(?:verses?\s+)?\d)))"
);
/// Speech-to-text spellings of book names, only before a number.
static MISSPELLED_BOOK: LazyLock<Pattern> = pattern!(
    r"(?:\b(mathew|matthews|ecclesiastics|ecclesiastic|duteronomy|deutronomy|deuteronomi|leviticus|levitikus|revalation|revelations?)(?=\s+(?:chapter\s+)?\d))"
);
/// "Saint John", "St. Matthew": the gospel, when a chapter or verse follows.
static SAINT: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:saint|st\.?)\s+(?=(?:matthew|mark|luke|john)\s+(?:chapter\s+)?(?:\d|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty)))"
);
// These spellings can be ordinary speech. Require a chapter and a verse
// with at least one explicit cue before replacing the book.
static SPOKEN_BOOK: LazyLock<Pattern> = pattern!(
    r"\b(ecclesia|ecclesis|ecclesiast|junah|number(?=\s+(?:chapter\b|\d+\s*:)))(?=\s+(?:chapter\s+\d+[,\s]+(?:verses?\s+)?\d+\b|\d+[,\s]+verses?\s+\d+\b|\d+\s*[:.]\s*\d+\b))"
);
/// "Isaiah 1.8" for Isaiah 1:8; "numbers 1.5 million" stays a quantity.
static DECIMAL_VERSE: LazyLock<Pattern> = pattern!(
    r"\b((?:[1-3]\s+)?[a-z]{3,}(?:\s+of\s+solomon)?)(\s+(?:chapter\s+)?)(\d{1,3})\.(\d{1,3})\b(?!\.\d|\s*(?:%|percent|per\s+cent|hundred|thousand|million|billion|trillion))"
);
/// "Chapter 5 of Matthew, verse 3": only with a verse after it.
static CHAPTER_OF_BOOK: LazyLock<Pattern> = pattern!(
    r"(?:\bchapter\s+([a-z0-9]+)\s+(?:of|in)\s+(?:the\s+(?:book|gospel)\s+(?:of\s+)?)?((?:[1-3]\s+)?[a-z]+(?:\s+of\s+solomon)?)(?=[,\s]+verses?\b))"
);
/// "Chapter 12, the first verse": an ordinal verse right after its chapter.
static CHAPTER_ORDINAL_VERSE: LazyLock<Pattern> = pattern!(
    r"(?:(\bchapter\s+[a-z0-9]+[,\s]+)(?:the\s+)?(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|eleventh|twelfth|thirteenth|fourteenth|fifteenth|sixteenth|seventeenth|eighteenth|nineteenth|twentieth)\s+verse\b)"
);
static CORRECTION: LazyLock<Pattern> = pattern!(
    r"(?:(\bverse\s+|:\s*|\b\d+\s*,?\s+)\d+\s*[,.;-]?\s*(?:(?:oh|no|i'm)(?:,|\s)+)*(?:sorry|i mean|i meant|correction|rather|make that)\s*[,.;-]?\s*(?:verse\s+)?(\d+)\b(?!\s*:|\s*,?\s+(?:verse\s+)?\d))"
);
// "John 3:16, sorry, 4:12": the chapter was wrong too.
static CORRECTED_CHAPTER: LazyLock<Pattern> = pattern!(
    r"(?:\b\d+(?:\s*:\s*|\s*,?\s+(?:verse\s+)?)\d+\s*[,.;-]?\s*(?:(?:oh|no|i'm)(?:,|\s)+)*(?:sorry|i mean|i meant|correction|rather|make that)\s*[,.;-]?\s*(?:chapter\s+)?(\d+)(?:\s*:\s*|\s*,?\s+(?:verse\s+)?)(\d+)\b)"
);
static CORRECTION_MARK: LazyLock<Pattern> = pattern!(
    r"(?:(?:[,.;]|\s)*\b(?:(?:oh|no|i'm)(?:,|\s)+)*(?:sorry|i mean|i meant|correction|rather|make that|scratch that)\b(?:[,.;]|\s)*(?:(?:it's|it\s+is|that's|in|to|go\s+to)\s+)?)"
);
// Ordinals count only where a book and chapter follow, so "the second verse"
// of a song stays narration.
static SPOKEN_ORDINAL_CHAPTER: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:the\s+)?(?:(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:-|\s))?(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|eleventh|twelfth|thirteenth|fourteenth|fifteenth|sixteenth|seventeenth|eighteenth|nineteenth|twentieth|thirtieth|fortieth|fiftieth|sixtieth|seventieth|eightieth|ninetieth|\d+(?:st|nd|rd|th))\s+chapter\s+(?:of|in)\s+(?:the\s+(?:book|gospel|epistle|letter)\s+of\s+)?((?:[1-3]\s+)?[a-z]+(?:\s+of\s+solomon)?)\b)"
);
static SPOKEN_ORDINAL_VERSE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:the\s+)?(?:(twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:-|\s))?(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|eleventh|twelfth|thirteenth|fourteenth|fifteenth|sixteenth|seventeenth|eighteenth|nineteenth|twentieth|thirtieth|fortieth|fiftieth|sixtieth|seventieth|eightieth|ninetieth)\s+verse(?=\s+(?:of|in|from)\s+(?:the\s+book\s+of\s+)?(?:[1-3]\s+)?[a-z]+(?:\s+of\s+solomon)?\s+(?:chapter\s+)?(?:\d|one\b|two\b|three\b|four\b|five\b|six\b|seven\b|eight\b|nine\b|ten\b|eleven\b|twelve\b|thirteen\b|fourteen\b|fifteen\b|sixteen\b|seventeen\b|eighteen\b|nineteen\b|twenty\b|thirty\b|forty\b|fifty\b|sixty\b|seventy\b|eighty\b|ninety\b)))"
);
const ORDINALS: &[(&str, u32)] = &[
    ("first", 1),
    ("second", 2),
    ("third", 3),
    ("fourth", 4),
    ("fifth", 5),
    ("sixth", 6),
    ("seventh", 7),
    ("eighth", 8),
    ("ninth", 9),
    ("tenth", 10),
    ("eleventh", 11),
    ("twelfth", 12),
    ("thirteenth", 13),
    ("fourteenth", 14),
    ("fifteenth", 15),
    ("sixteenth", 16),
    ("seventeenth", 17),
    ("eighteenth", 18),
    ("nineteenth", 19),
    ("twentieth", 20),
    ("thirtieth", 30),
    ("fortieth", 40),
    ("fiftieth", 50),
    ("sixtieth", 60),
    ("seventieth", 70),
    ("eightieth", 80),
    ("ninetieth", 90),
];
// "The second epistle of Paul to Timothy".
static EPISTLE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:the\s+)?(?:(first|second|third|1st|2nd|3rd)\s+)?(?:epistle|letter|book)\s+(?:of\s+(?:(?:the\s+)?apostle\s+|saint\s+|st\.?\s+)*paul\s+(?:the\s+apostle\s+)?)?(to|of)\s+(?:the\s+)?(samuel|kings|chronicles|romans|corinthians|galatians|ephesians|philippians|colossians|thessalonians|timothy|titus|philemon|hebrews|peter|john)\b)"
);
// "Twenty-eight down to thirty".
static RANGE_WORDS: LazyLock<Pattern> = pattern!(
    r"(?:\b(\d+)\s*,?\s+(?:(?:all\s+the\s+way|right)\s+(?:down\s+)?|down\s+)(?:to|through)\s+(?:verses?\s+)?(?=\d))"
);
static VERSE_CUE: LazyLock<Pattern> = pattern!(r"(?:\bverses?\s+)");
static VERSE_LIST: LazyLock<Pattern> =
    pattern!(r"(?:^verses?\s+(\d+(?:(?:,\s*(?:and\s+)?|\s+and\s+)\d+)+))");
static DIGITS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[0-9]+").expect("valid digit pattern"));

fn number_word(word: &str) -> u32 {
    NUMBER_WORDS
        .iter()
        .find_map(|&(name, value)| (name == word).then_some(value))
        .expect("matched number word")
}

fn digits(word: &str) -> u32 {
    word.parse().expect("matched bounded digits")
}

pub fn canonical_book(raw: &str) -> Option<&'static str> {
    let spaced = raw
        .split(is_whitespace)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let compact = spaced.replace(' ', "");
    [spaced, compact].iter().find_map(|spelling| {
        CANONICAL_BOOKS
            .iter()
            .find_map(|&(name, book)| (name == spelling).then_some(book))
    })
}

fn valid(book: &str, chapter: u32, verse: u32) -> bool {
    is_valid_scripture_reference(book, chapter.into(), verse.into(), None)
}

pub(crate) fn normalize(text: &str) -> String {
    let mut text = text.to_lowercase();
    macro_rules! replace {
        ($pattern:ident, $replacement:expr) => {
            match $pattern.try_replacen(&text, 0, $replacement) {
                Ok(Cow::Owned(normalized)) => text = normalized,
                Ok(Cow::Borrowed(_)) => {}
                Err(error) => tracing::debug!(%error, rule = stringify!($pattern), "citation normalization failed"),
            }
        };
    }
    replace!(DASH, "-");
    replace!(YEAR_MARK, "");
    replace!(FILLER_WORD_RE, "");
    replace!(POSSESSIVE_BEFORE_NUMBER_RE, "");
    replace!(PHILIPPIANS_MISSPELLING_RE, "philippians");
    replace!(SONG_OF_SONGS_RE, "song of solomon");
    replace!(PSALMS_MISSPELLING_RE, "psalms");
    replace!(PHILIPPINES_RE, "philippians");
    replace!(SINGULAR_BOOK_RE, "${1}s");
    replace!(SAINT, "");
    replace!(MISSPELLED_BOOK, |c: &Captures<'_, str>| match &c[1] {
        "mathew" | "matthews" => "matthew",
        "ecclesiastics" | "ecclesiastic" => "ecclesiastes",
        "duteronomy" | "deutronomy" | "deuteronomi" => "deuteronomy",
        "leviticus" | "levitikus" => "leviticus",
        _ => "revelation",
    });
    replace!(ORDINAL_PREFIX_RE, |c: &Captures<'_, str>| match &c[1] {
        "first" | "1st" => "1 ",
        "second" | "2nd" => "2 ",
        _ => "3 ",
    });
    replace!(EPISTLE, |c: &Captures<'_, str>| match c.get(1) {
        Some(n) => {
            let number = match n.as_str() {
                "first" | "1st" => 1,
                "second" | "2nd" => 2,
                _ => 3,
            };
            format!("{number} {}", &c[3])
        }
        None if &c[2] == "to" => c[3].to_owned(),
        None => c[0].to_owned(),
    });
    replace!(SPOKEN_ORDINAL_CHAPTER, |c: &Captures<'_, str>| {
        match canonical_book(&c[3]) {
            Some(_) => format!("{} chapter {}", &c[3], ordinal(c)),
            None => c[0].to_owned(),
        }
    });
    replace!(CHAPTER_OF_BOOK, |c: &Captures<'_, str>| {
        match canonical_book(&c[2]) {
            Some(_) => format!("{} chapter {}", &c[2], &c[1]),
            None => c[0].to_owned(),
        }
    });
    replace!(CHAPTER_ORDINAL_VERSE, |c: &Captures<'_, str>| {
        let n = ORDINALS
            .iter()
            .find_map(|&(name, value)| (name == &c[2]).then_some(value))
            .expect("matched ordinal");
        format!("{}verse {n}", &c[1])
    });
    replace!(SPOKEN_ORDINAL_VERSE, |c: &Captures<'_, str>| format!(
        "verse {}",
        ordinal(c)
    ));
    replace!(ROMAN_PREFIX_RE, |c: &Captures<'_, str>| format!(
        "{} ",
        c[1].len()
    ));
    replace!(NUMBER_CUE, "${1} ");
    replace!(ACTS, "acts");
    replace!(SINGULAR_ACTS, "of acts");
    replace!(MIXED_DIGIT_FIRST, |c: &Captures<'_, str>| {
        (digits(&c[1]) * 10 + number_word(&c[2])).to_string()
    });
    replace!(MIXED_WORD_FIRST, |c: &Captures<'_, str>| {
        (number_word(&c[1]) + digits(&c[2])).to_string()
    });
    replace!(PSALM_HUNDREDS, |c: &Captures<'_, str>| {
        let tens = c.get(2).or_else(|| c.get(3)).expect("matched tens");
        let unit = c.get(4).map_or(0, |unit| number_word(unit.as_str()));
        format!("{} {}", &c[1], 100 + number_word(tens.as_str()) + unit)
    });
    replace!(SPOKEN_CHAPTER_VERSE_RE, |c: &Captures<'_, str>| {
        let chapter = number_word(&c[2]);
        let verse = number_word(&c[3]);
        if canonical_book(&c[1])
            .is_some_and(|book| !valid(book, chapter + verse, 1) && valid(book, chapter, verse))
        {
            format!("{} {chapter}:{verse}", &c[1])
        } else {
            c[0].to_owned()
        }
    });
    replace!(COMPOUND, |c: &Captures<'_, str>| {
        (number_word(&c[1]) + number_word(&c[2])).to_string()
    });
    replace!(SINGLE_NUMBER_WORD_RE, |c: &Captures<'_, str>| number_word(
        &c[0]
    )
    .to_string());
    if text.contains("psalm") {
        replace!(PSALM_DIGITS, |c: &Captures<'_, str>| {
            let digit = |s: &str| s.parse::<u32>().unwrap_or(0);
            let chapter = 100 + digit(&c[2]) * 10 + digit(&c[3]);
            if valid("Psalms", chapter, 1) {
                format!("{}{chapter}", &c[1])
            } else {
                c[0].to_owned()
            }
        });
    }
    replace!(HUNDREDS, |c: &Captures<'_, str>| {
        (digits(&c[1]) * 100 + digits(&c[2])).to_string()
    });
    replace!(ROUND_HUNDREDS, |c: &Captures<'_, str>| (digits(&c[1])
        * 100)
        .to_string());
    replace!(ORDINAL_VERSE, "verse ${1}");
    replace!(VERSUS_BETWEEN_NUMBERS_RE, "${1}verse");
    replace!(DICTATED_CITATION_RE, "${1} ${2}:${3}");
    if text.contains("from verse") && text.contains("chapter") {
        replace!(REPEATED_CHAPTER, "${1} ${2}");
    }
    replace!(VERSE_LEAD_IN_RE, " ");
    replace!(SPOKEN_BOOK, |c: &Captures<'_, str>| match &c[1] {
        "junah" => "jonah",
        "number" => "numbers",
        _ => "ecclesiastes",
    });
    replace!(DECIMAL_VERSE, |c: &Captures<'_, str>| {
        if canonical_book(&c[1]).is_some_and(|book| valid(book, digits(&c[3]), digits(&c[4]))) {
            format!("{}{}{}:{}", &c[1], &c[2], &c[3], &c[4])
        } else {
            c[0].to_owned()
        }
    });
    replace!(VERSE_OF_BOOK_RE, "${2} ${3} verse ${1}");
    replace!(SINGLE_CHAPTER, "${1} 1 ");
    replace!(RANGE_WORDS, "${1} to ");
    replace!(CORRECTED_CHAPTER, "${1}:${2}");
    replace!(CORRECTION, "${1}${2}");
    replace!(TWO_FOR_TO, |c: &Captures<'_, str>| {
        let to = if digits(&c[2]) < digits(&c[3]) {
            "to"
        } else {
            "2"
        };
        format!("{}{} {to} ", &c[1], &c[2])
    });
    drop_corrected(text)
}

/// The number an ordinal pattern matched: tens word (group 1) and ordinal (2).
fn ordinal(c: &Captures<'_, str>) -> u32 {
    let word = &c[2];
    let unit = ORDINALS
        .iter()
        .find_map(|&(name, value)| (name == word).then_some(value))
        .or_else(|| word.trim_end_matches(char::is_alphabetic).parse().ok())
        .expect("matched ordinal");
    c.get(1).map_or(0, |tens| number_word(tens.as_str())) + unit
}

/// "John 3:16, sorry, Luke 4:18" asks for Luke only: a whole citation after
/// the correction replaces the one before it.
fn drop_corrected(mut text: String) -> String {
    let mut from = 0;
    while let Ok(Some(mark)) = CORRECTION_MARK.on(&text).find_from_pos(&text, from) {
        let (start, end) = (mark.start(), mark.end());
        from = end;
        let replaced = match_normalized(&text[end..], false)
            .first()
            .is_some_and(|next| text[end..].starts_with(&next.source_text));
        if replaced
            && let Some(last) = match_normalized(&text[..start], false).pop()
            && let Some(at) = text[..start].rfind(&last.source_text)
        {
            text.replace_range(at..end, "");
            from = at;
        }
    }
    text
}

/// What follows when an utterance opens with a correction ("sorry, 17").
pub(crate) fn opening_correction(text: &str) -> Option<&str> {
    let mark = CORRECTION_MARK.find(text).ok()??;
    let rest = text[mark.end()..].trim_matches(is_whitespace);
    (mark.start() == 0 && !rest.is_empty()).then_some(rest)
}

pub fn has_corrupted_scripture_citation(text: &str) -> bool {
    CORRUPTED_CITATION_RE
        .is_match(&normalize(text))
        .unwrap_or(false)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExplicitCitation {
    pub book: &'static str,
    pub chapter: f64,
    pub verse_start: f64,
    pub verse_end: Option<f64>,
    pub source_text: String,
}

impl ExplicitCitation {
    /// A citation placed by context, written out as `Book C:V[-E]`.
    pub fn placed(
        book: &'static str,
        chapter: f64,
        verse_start: f64,
        verse_end: Option<f64>,
    ) -> Self {
        let end = verse_end.map_or_else(String::new, |end| format!("-{end}"));
        Self {
            book,
            chapter,
            verse_start,
            verse_end,
            source_text: format!("{book} {chapter}:{verse_start}{end}"),
        }
    }
}

/// Some recognizers write "three to six" as 326, or two consecutive
/// two-digit verses as one number. Never reinterpret a valid verse.
fn packed_range(book: &str, chapter: f64, raw: &str) -> Option<(f64, f64)> {
    let (left, right) = match raw.len() {
        3 | 5 if raw.as_bytes()[raw.len() / 2] == b'2' => {
            (&raw[..raw.len() / 2], &raw[raw.len() / 2 + 1..])
        }
        4 => raw.split_at(2),
        _ => return None,
    };
    if left.starts_with('0') || right.starts_with('0') {
        return None;
    }
    let (start, end) = (string_to_number(left), string_to_number(right));
    (start < end
        && (raw.len() != 4 || end == start + 1.0)
        && is_valid_scripture_reference(book, chapter, start, Some(end)))
    .then_some((start, end))
}

fn split_merged(book: &str, raw: &str) -> Option<(u32, u32)> {
    if !(3..=4).contains(&raw.len()) || valid(book, digits(raw), 1) {
        return None;
    }
    let mut readings = (1..raw.len()).filter_map(|cut| {
        let (chapter, verse) = raw.split_at(cut);
        let reading = (digits(chapter), digits(verse));
        (!verse.starts_with('0') && valid(book, reading.0, reading.1)).then_some(reading)
    });
    let first = readings.next()?;
    readings.next().is_none().then_some(first)
}

pub fn match_explicit_scriptures(text: &str, split_merged_digits: bool) -> Vec<ExplicitCitation> {
    match_normalized(&normalize(text), split_merged_digits)
}

pub(crate) fn match_normalized(
    normalized: &str,
    split_merged_digits: bool,
) -> Vec<ExplicitCitation> {
    let pattern_text = if normalized.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(normalized.to_ascii_lowercase())
    } else {
        Cow::Borrowed(normalized)
    };
    let mut results = Vec::new();
    let mut offset = 0;
    while let Ok(Some(c)) = CITATION_RE.captures_from_pos(pattern_text.as_ref(), offset) {
        let matched = c.get(0).expect("whole citation");
        offset = matched.end();
        let Some(book) = canonical_book(&c[1]) else {
            continue;
        };
        // A repeated numbered book can look like the preceding chapter's
        // first verse. Restart at the ordinal so the next citation stays intact.
        if let Some(number) = c.get(3)
            && matches!(number.as_str(), "1" | "2" | "3")
            && c[1].starts_with(number.as_str())
            && pattern_text[number.start()..].starts_with(&c[1])
            && !matched.as_str().contains("verse")
            && !matched.as_str().contains(':')
        {
            offset = number.start();
            continue;
        }
        let mut chapter = string_to_number(&c[2]);
        let mut verse_start = c.get(3).map_or(1.0, |m| string_to_number(m.as_str()));
        let mut verse_end = c.get(5).map(|m| string_to_number(m.as_str()));
        let mut source_text = normalized[matched.start()..matched.end()].to_owned();
        if verse_end.is_some_and(|end| c[4].contains(',') && end != verse_start + 1.0) {
            verse_end = None;
        }
        if split_merged_digits && verse_end.is_none() {
            if let Some(raw) = c.get(3)
                && matched.as_str().contains(',')
                && !is_valid_scripture_reference(book, chapter, verse_start, None)
                && let Some((start, end)) = packed_range(book, chapter, raw.as_str())
            {
                verse_start = start;
                verse_end = Some(end);
            } else if c.get(3).is_none()
                && c[2].len() == 5
                && !matched.as_str().contains("chapter")
                && let Some((start, end)) =
                    packed_range(book, string_to_number(&c[2][..2]), &c[2][2..])
            {
                chapter = string_to_number(&c[2][..2]);
                verse_start = start;
                verse_end = Some(end);
                source_text = format!("{} {chapter}:{start}-{end}", &c[1]);
            }
        }
        if c.get(3).is_none()
            && split_merged_digits
            && let Some((split_chapter, split_verse)) = split_merged(book, &c[2])
        {
            chapter = split_chapter.into();
            verse_start = split_verse.into();
            let raw_book = c.get(1).expect("matched book");
            source_text = format!(
                "{} {chapter}:{verse_start}",
                &normalized[raw_book.start()..raw_book.end()]
            );
        }
        let mut reference = ExplicitCitation {
            book,
            chapter,
            verse_start,
            verse_end,
            source_text,
        };
        let list_at = VERSE_CUE.find(matched.as_str()).ok().flatten();
        if let Some(cue) = list_at
            && let Ok(Some(list)) =
                VERSE_LIST.captures(&normalized[matched.start() + cue.start()..])
        {
            offset = matched.start() + cue.start() + list[0].len();
            reference.source_text = normalized[matched.start()..offset].to_owned();
            let numbers: Vec<_> = DIGITS
                .find_iter(&list[1])
                .map(|m| string_to_number(m.as_str()))
                .collect();
            if numbers.len() == 2 && numbers[1] == numbers[0] + 1.0 {
                reference.verse_start = numbers[0];
                reference.verse_end = Some(numbers[1]);
                results.push(reference);
            } else {
                results.extend(numbers.into_iter().map(|verse_start| ExplicitCitation {
                    verse_start,
                    verse_end: None,
                    ..reference.clone()
                }));
            }
        } else {
            results.push(reference);
        }
    }
    results.retain_mut(|r| {
        let is_valid = |verse| is_valid_scripture_reference(r.book, r.chapter, verse, r.verse_end);
        if is_valid(r.verse_start) {
            return true;
        }
        if r.verse_end.is_none()
            && (30.0..=90.0).contains(&r.verse_start)
            && r.verse_start % 10.0 == 0.0
        {
            let teen = r.verse_start / 10.0 + 10.0;
            if is_valid(teen) {
                r.verse_start = teen;
                return true;
            }
        }
        false
    });
    results
}
static NAMED_CITATION_RE: LazyLock<Pattern> = pattern!(
    r"(?:\b(?:song of solomon|1 thessalonians|2 thessalonians|1 corinthians|2 corinthians|1 chronicles|2 chronicles|ecclesiastes|lamentations|deuteronomy|philippians|revelations|colossians|revelation|leviticus|zephaniah|zechariah|galatians|ephesians|1 timothy|2 timothy|1 samuel|2 samuel|nehemiah|proverbs|jeremiah|habakkuk|philemon|genesis|numbers|1 kings|2 kings|ezekiel|obadiah|malachi|matthew|1 thess|2 thess|hebrews|1 peter|2 peter|exodus|joshua|judges|1 king|2 king|esther|psalms|isaiah|daniel|haggai|romans|1thess|2thess|1 john|2 john|3 john|1 sam|2 sam|1 chr|2 chr|psalm|hosea|jonah|micah|nahum|1 cor|2 cor|1 tim|2 tim|titus|james|1 pet|2 pet|exod|deut|josh|judg|ruth|1sam|2sam|1kgs|2kgs|1chr|2chr|ezra|esth|prov|eccl|song|ezek|joel|amos|obad|zeph|zech|matt|mark|luke|john|acts|1cor|2cor|phil|1tim|2tim|phlm|1pet|2pet|jude|gen|lev|num|jdg|1sa|2sa|1ki|2ki|neh|job|psa|pro|prv|ecc|sos|isa|jer|lam|eze|dan|hos|jon|mic|nah|hab|zep|hag|zec|mal|mrk|luk|jhn|rom|1co|2co|gal|eph|php|col|1th|2th|1ti|2ti|tit|phm|heb|jas|1pe|2pe|1jn|2jn|3jn|rev|gn|ex|nu|dt|ps|ob|mt|mk|lk|jn|rv)\b\s+(?:chapter\b|\d+\b))"
);
static BOOK_ONLY_LEAD_IN: LazyLock<Pattern> = pattern!(
    r"(?:^(?:(?:and|so|now|okay|ok),?\s+)?(?:(?:let's|let\s+us|we're\s+going\s+to|we\s+are\s+going\s+to|i\s+want\s+you\s+to|please)\s+)?(?:(?:go|turn|open|flip|come)\s+(?:with\s+me\s+)?(?:(?:your|our)\s+bibles?\s+)?(?:with\s+me\s+)?(?:to|in(?:to)?)\s+)?(?:the\s+(?:book|gospel|epistle|letter)\s+of\s+)?)"
);

pub(crate) fn named_citation(text: &str) -> bool {
    NAMED_CITATION_RE.is_match(text).unwrap_or(false)
}

pub(crate) fn corrupted_normalized(text: &str) -> bool {
    CORRUPTED_CITATION_RE.is_match(text).unwrap_or(false)
}

pub(crate) fn bare_book(text: &str) -> Option<&'static str> {
    let stripped = BOOK_ONLY_LEAD_IN
        .try_replacen(text.trim_end_matches(['.', ',', '!', '?', ';', ':']), 1, "")
        .ok()?;
    canonical_book(&stripped)
}

/// Resolve speech selected by an operator without changing the live detector.
pub fn review_query(text: &str, current: Option<&str>) -> String {
    let spoken = normalize(text);
    let direct = match_normalized(&spoken, true);
    let context = if direct.is_empty() && !named_citation(&spoken) {
        current
            .and_then(|r| r.rsplit_once(':'))
            .and_then(|(chapter, _)| {
                let (_, verse) = spoken.split_once("verse ")?;
                match_normalized(
                    &format!(
                        "{} verse {}",
                        chapter.to_lowercase(),
                        verse.trim_start_matches("number ")
                    ),
                    true,
                )
                .pop()
            })
    } else {
        None
    };
    if let Some(r) = direct.last().or(context.as_ref()) {
        let end = r.verse_end.map(|n| format!("-{n}")).unwrap_or_default();
        return format!("{} {}:{}{}", r.book, r.chapter, r.verse_start, end);
    }
    text.to_owned()
}
