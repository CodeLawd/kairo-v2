import unittest

from adaptive import confirmed, stream


class Timing(unittest.TestCase):
    def test_new_words_confirm_same_verse(self):
        call = "Open Luke chapter 8, verse 12."
        rows = [("a", 1, 0, "I", call), ("a", 1, 320, "I", call + " It says")]
        self.assertEqual(list(stream(rows)), rows[1:])

    def test_unfinished_and_revised_calls_wait(self):
        for suffix in ["3 is", " and 15", " through 17", ", sorry", " all the way", "..."]:
            self.assertFalse(confirmed("Acts 10 verse 2", "Acts 10 verse 2" + suffix))

    def test_final_cancels_at_deadline(self):
        rows = [("a", 1, 0, "I", "Acts 10"), ("a", 1, 400, "F", "Acts 10:2")]
        self.assertEqual(list(stream(rows)), rows[1:])

    def test_silence_preserves_standard_delay(self):
        rows = [("a", 1, 0, "I", "Acts 10"), ("a", 1, 500, "F", "Acts 10:2")]
        self.assertEqual(list(stream(rows)), [("a", 1, 400, "I", "Acts 10"), rows[1]])

    def test_reconnect_discards_previous_speech(self):
        rows = [("a", 1, 0, "I", "Acts 10 verse 2"), ("a", 2, 600, "I", "Acts 10 verse 2 says")]
        self.assertEqual(list(stream(rows)), [])

    def test_number_change_restarts_with_longer_hold(self):
        rows = [("a", 1, 0, "I", "Acts chapter 10, verse 25."),
                ("a", 1, 320, "I", "Acts chapter 10, verse 23."),
                ("a", 1, 920, "F", "Acts 10:23")]
        self.assertEqual(list(stream(rows)), [("a", 1, 870, "I", "Acts 10:23."), rows[-1]])

    def test_single_digit_and_correction_stay_unmodified(self):
        for call in ["Acts 10 verse 2.", "Sorry, Acts 10 verse 23.", "Read it. Acts 10 verse 23."]:
            rows = [("a", 1, 0, "I", call), ("a", 1, 600, "F", call)]
            self.assertEqual(list(stream(rows))[0], ("a", 1, 400, "I", call))

    def test_compact_reference_can_be_cancelled(self):
        rows = [("a", 1, 0, "I", "Acts 10:23."), ("a", 1, 40, "F", "Acts 10:24.")]
        self.assertEqual(list(stream(rows)), rows[1:])

    def test_only_full_context_numbers_use_token_scores(self):
        for kind, score, expected in [("O", .98, 240), ("O", .5, 400), ("I", .98, 360)]:
            rows = [("a", 1, 0, kind, "Acts chapter 10, verse 23."),
                    ("a", 1, 620, "F", "Acts 10:23")]
            self.assertEqual(list(stream(rows, {0: score}))[0][2], expected)

    def test_high_score_never_overrides_a_numeric_revision(self):
        rows = [("a", 1, 0, "O", "Acts 10 verse 12."),
                ("a", 1, 160, "O", "Acts 10 verse 23."),
                ("a", 1, 600, "F", "Acts 10:23")]
        self.assertEqual(list(stream(rows, {0: .99, 160: .99})), rows[-1:])

    def test_uncertain_numbers_keep_the_detectors_verse_guard(self):
        text = "Acts chapter 10, verse 23."
        rows = [("a", 1, 0, "O", text), ("a", 1, 640, "F", "Acts 10:24")]
        self.assertEqual(list(stream(rows, {0: .5}))[0][-1], text)

    def test_repeated_ordinal_waits_for_book(self):
        rows = [("a", 1, 0, "O", "1 Kings chapter 4, 1"),
                ("a", 1, 520, "I", "1 Kings chapter 4, 1 Kings"),
                ("a", 1, 700, "F", "1 Kings 4:7")]
        self.assertEqual(list(stream(rows, {0: .99})), rows[-1:])

    def test_fast_single_digit_needs_punctuation_and_strong_score(self):
        for suffix, score, delay in [(".", .998, 60), ("", .998, 400), (".", .98, 400)]:
            rows = [("a", 1, 0, "O", "Acts chapter 10 verse 3" + suffix),
                    ("a", 1, 500, "F", "Acts 10:3")]
            self.assertEqual(list(stream(rows, {0: score}))[0][2], delay)

    def test_weak_guess_can_be_replaced_after_a_refresh(self):
        rows = [("a", 1, 0, "O", "Acts chapter 10 verse 12."),
                ("a", 1, 200, "O", "Acts chapter 10 verse 23."),
                ("a", 1, 600, "F", "Acts 10:23")]
        self.assertEqual(list(stream(rows, {0: .4, 200: .998})),
                         [("a", 1, 360, "I", "Acts 10:23."), rows[-1]])

    def test_fast_hold_is_still_cancellable(self):
        rows = [("a", 1, 0, "O", "Acts chapter 10 verse 3."),
                ("a", 1, 60, "F", "Acts 10:31")]
        self.assertEqual(list(stream(rows, {0: .999})), rows[-1:])
