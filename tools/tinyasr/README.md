# TinyASR sermon replay

This experiment targets TinyASR commit `c2e03f2`. The Kairo app does not load
this experimental decoder. Kairo's interim chapter prefetch runs independently.

Use a disposable local copy of TinyASR. From the Kairo repository root, set
`ASR` to that copy's absolute path and run the following commands.

```sh
git -C "$ASR" apply --check "$PWD/tools/tinyasr/decoder.patch"
git -C "$ASR" apply "$PWD/tools/tinyasr/decoder.patch"
cp tools/tinyasr/main.rs tools/tinyasr/terms "$ASR/src/"
cargo build --manifest-path "$ASR/Cargo.toml" --release --bin tinyasr
python3 -B -m unittest discover -s tools/tinyasr
```

From a directory containing the uncompressed English-capable model named
`asr`, the VAD model named `vad`, and a mono signed 16-bit little-endian
16 kHz recording, run one clip at a time. Set `KAIRO` to the Kairo root.

```sh
"$ASR/target/release/tinyasr" sermon.pcm > sermon.raw 2> sermon.perf
python3 "$KAIRO/tools/tinyasr/adaptive.py" sermon.perf < sermon.raw > scored.tsv
python3 "$KAIRO/tools/tinyasr/adaptive.py" < sermon.raw > timing-only.tsv
```

The TSV fields are clip, stream ID, audio milliseconds, event type and text.
Pass I as interim and F as final to the live scripture detector. Advance its
clock before each event. Raw O events have no speculative streaming tail.

The patch requests a full-context pass every 160 ms during speech. TinyASR
can defer it under load. The score is the minimum probability of the digit
tokens in the final word of a full-context update. It is a heuristic and
does not give the probability that the entire scripture is correct.
The score file is keyed by audio milliseconds and belongs to one clip only.
The timer replay uses audio time and excludes compute, rendering and lookup.

The replay can release an explicit verse after 60 ms when the numeric score
is at least 0.995. Single digits also require a trailing period. A changed
number needs 550 ms unless the previous score was below 0.95 and the new
score is at least 0.99, in which case the timer waits 160 ms. Lower scores
retain the detector's normal checks. These thresholds were tuned on the
replay corpus and still need validation on new recordings.
