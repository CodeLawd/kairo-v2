"""Replay TinyASR TSV events with the same decisions as a cancellable live timer."""

import re

HOLD_MS = 400
MIN_SCORE = 0.95
FAST_SCORE = 0.995
# Require the same prefix through a complete number, then new speech. A list,
# range, or correction can still change what the operator needs to see.
VERSE = re.compile(r"\bverse [0-9]{1,3}$", re.I)
WORD = re.compile(r"""[ .,!?«“"]+([a-zA-Z]{2,})\b""")
UNSETTLED = re.compile(r"\b(?:sorry|i mean|rather|correction|make that|no)\b", re.I)
CONTINUATION = {"and", "or", "to", "through", "until", "all", "verses", "verse", "but"}


def confirmed(previous, current):
    prefix = previous.rstrip(" .,!?")
    if not VERSE.search(prefix) or not current.startswith(prefix):
        return False
    word = WORD.match(current, len(prefix))
    return bool(word and word[1].lower() not in CONTINUATION and not UNSETTLED.search(current))


PAIR = re.compile(
    r"\b(?:chapter )?(\d{1,3}),? (?:and )?(?:in )?verse (\d{1,3})[.!?]*$", re.I
)
COMPACT = re.compile(r"\b[A-Z][a-z]+ \d{1,3}(?:, |:)\d{1,3}\.$")


# A repeated book can begin immediately after the chapter, e.g. "2 Kings
# chapter 4, 2 Kings ...". Wait for the next word to disambiguate.
ORDINAL = re.compile(
    r"\b([123]) (?:Samuel|Kings|Chronicles|Corinthians|Thessalonians|Timothy|Peter|John)"
    r" (?:chapter )?\d+,? +\1[.!? ]*$", re.I
)


def schedule(previous, text, confidence=None, previous_score=None):
    """Only canonicalize the detector input. Keep the raw transcript for confirmation."""
    if ORDINAL.search(text):
        return 1000, text
    if UNSETTLED.search(text):
        return HOLD_MS, text
    pair = PAIR.search(text)
    strong = confidence is not None and confidence >= FAST_SCORE
    # A lone digit can still grow into a longer number. Require both a
    # full-context score and sentence punctuation before shortening its hold.
    if (
        pair
        and (len(pair[2]) >= 2 or (strong and text.endswith(".")))
        and not re.search(r"[.!?] ", text)
    ):
        prior = PAIR.search(previous)
        if confidence is not None and confidence < MIN_SCORE:
            return HOLD_MS, text
        if prior and prior[2] != pair[2]:
            # Give a clear correction one refresh. Conflicting high scores
            # still need the longer hold, as do unscored revisions.
            corrected = (
                confidence is not None and confidence >= 0.99
                and previous_score is not None and previous_score < MIN_SCORE
            )
            delay = 160 if corrected else 550
        elif confidence is None:
            delay = 360
        else:
            delay = 60 if strong else 240
        return delay, f"{text[:pair.start()]}{pair[1]}:{pair[2]}."
    if COMPACT.search(text):
        return (60 if confidence is None or confidence >= MIN_SCORE else HOLD_MS), text
    return HOLD_MS, text


def stream(rows, scores=None):
    """One clip per stream. A new event cancels the pending interim, even at equality."""
    pending = None
    previous_score = None
    previous = ""
    for clip, epoch, stamp, kind, text in rows:
        now = int(stamp)
        if pending and pending[:2] != (clip, epoch):
            previous, previous_score = "", None
            pending = None
        if pending and pending[2] < now:
            yield pending
        pending = None
        # Only a full-context decode can supply a numeric score. Streaming tails
        # are provisional, even when their timestamp matches a scored event.
        confidence = None
        if kind == "O":
            if scores is not None:
                confidence = scores.get(now)
            kind = "I"
        if kind != "I":
            yield clip, epoch, now, kind, text
            previous, previous_score = "", None
            continue
        if confirmed(previous, text):
            yield clip, epoch, now, kind, text
            previous, previous_score = "", None
        else:
            delay, value = schedule(previous, text, confidence, previous_score)
            previous_score = confidence
            pending = clip, epoch, now + delay, kind, value
            previous = text
    # The recording stopped. No synthetic final or trailing timer tick.


def read_scores(lines):
    # One clip per sidecar. The decoder also logs a timing summary.
    return {int(ms): float(value) for line in lines if line.startswith("score ")
            for _, ms, value in [line.split()]}


if __name__ == "__main__":
    import sys

    rows = (line.rstrip("\r\n").split("\t", 4) for line in sys.stdin)
    scores = None
    if len(sys.argv) > 1:
        with open(sys.argv[1]) as sidecar:
            scores = read_scores(sidecar)
    for event in stream(rows, scores):
        print(*event, sep="\t")
