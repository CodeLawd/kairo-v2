# Imagine evaluation

## Image comparison

Copy an entry from [images.json](images.json) into a local case file as a single JSON object. Add the exact prompt, exported originals, and a copy of the existing Imagine brief when available. Paths are relative to the case file. Use the same PNG reference for every edit. Set `original_prompt` only when the text matches the reported comparison.

Use `style` for the style supplied to the Imagine composer and `attachment` with `name` and `text` for source material. The raw control sends the exact typed prompt. Both planners receive the composed request that Imagine uses. When it differs from the typed prompt, a separate composed control sends it unchanged. Compare raw with composed to measure the effect of the added context, then compare composed with the rewrites.

Optional fields include `compiled_prompt` for the exact Imagine brief, `chatgpt_image` and `imagine_image` for the downloaded originals, and `chatgpt_context` and `imagine_context` for dates, visible settings, history, references and preferences. A local Imagine project JSON in `project` gives the planner the selected version and its history for a follow-up. Run new generations in fresh conversations and test follow-up edits separately.

```sh
cargo run -p kairo-imagine --example image_eval -- /path/to/case.json /path/to/new-audit
cargo run -p kairo-imagine --example image_eval -- /path/to/case.json /path/to/new-live-run --live
```

The first command records the request matrix without contacting the provider. With local originals it also creates an equal-size, blind review sheet under `images/review.html`. The live run uses `OPENAI_API_KEY` and defaults to two samples per variant, with six variants at the default settings and a seventh when the composed control is needed. It freezes the current brief for Flare and Sunburst at Medium and High, then compares the raw and purpose-aware briefs at Flare/Medium. To check the model–prompt interaction, set `briefs_from_report` to the first run’s report path (for example, `"first-run/report.json"` relative to the case file), then change `rewrite_model` and `rewrite_quality`. Keep the same prompt, style, attachment, and reference. The harness reuses both saved rewrites verbatim and skips both planner calls. Replay requires matching prompt inputs and both saved briefs. Check the account's model access before a paid run. If any required sample is missing, the live command exits unsuccessfully and marks the report incomplete. The report retains successful samples and individual errors.

Every call records its requested settings, latency, exact brief and any reported settings and token usage. The cost column estimates image-only cost at published uncached rates on 2026-11-29. Values are absent when the response lacks the token breakdown. Keep the case and output local. The review sheet uses neutral sample IDs and an optional common lyric overlay. Fill in `ratings.csv` before revealing the variants in `report.json`. Compare appeal, prompt fidelity, intended slide use, ties, and the first change you would make. Repeat promising results on fresh prompts. Where an original is missing, report the result as a reproduction.

Compare the originals with the Imagine preview and actual projection at matching sizes using the same files. Record aspect ratio, crop, scale and colour separately. If a material gap remains after testing model, quality and prompt, run matched-context comparisons of first generation and edits, and test the supported Responses image tool separately. Record exposed prompt revisions and unmatched settings. ChatGPT's internal configuration is unknown unless the product exposes it. [OpenAI image generation guide](https://developers.openai.com/api/docs/guides/image-generation?api=images) · [Flare](https://developers.openai.com/api/docs/models/gpt-image-2.6-flare) · [Sunburst](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst)

## Deck rehearsal

```sh
cargo run -p kairo-imagine --example deck_eval -- /path/to/new-deck-rehearsal
```

This run uses scripted plans and deterministic artwork. It creates the sermon, event announcements and a readability stress deck, then inserts a reflection in the sermon. Each output includes the source and plan, PNGs at 1920×1080, the saved version with review results, an editable PowerPoint, and a report of the exact artwork requests and render times. The offline run exercises composition, revision and export. Use the same sources with a live planner to evaluate source fidelity and the operator's first correction at presentation size. In PowerPoint, confirm that the slide copy, shapes, pictures and speaker notes can be edited.
