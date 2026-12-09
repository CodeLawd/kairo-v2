# Kairo launch film

Remotion project for the Kairo 2.1 launch film, about 69 s, in two cuts from one timeline:
`KairoWide` (1920 × 1080) and `KairoTall` (1080 × 1920), 30 fps.

Story: Sunday at an invented church in Surulere, Lagos (Living Waters Chapel). It opens cold in the room: the
pastor asks for Isaiah 40:29, the booth types the reference and puts up 40:2, the congregation murmurs and the
pastor patiently asks again. Then Kairo hears the next reference, stages it, and the volunteer sends it with
one click. The middle of the film covers auto-follow, lyric hotkeys, every output,
offline Bibles, audience questions and the recap. It ends on the live site's call to action.

Not part of the Cargo workspace. `node_modules/` and `out/` are ignored, and so is `../.env`.

## Regenerate

```bash
npm install
npm run voiceover   # one ElevenLabs take → public/voiceover/*.mp3, src/voiceover-durations.ts, src/voiceover-cues.ts
npm run foley       # the pastor, the murmur, typing, clicks, room tone → public/foley/*.mp3, src/foley-durations.ts
npm run music       # synthesised gospel bed at 84 BPM → public/music.mp3 (run after voiceover: it follows scene timing)
npm run stills      # one still per scene at 80 % of its length, both formats → out/stills/ (or: npm run stills hook / 300,900)
npm run render      # both cuts (--concurrency=2), then scripts/master.ts: -14 LUFS, true peak < -1 dBFS
npm run web         # muted 1280 px CRF 27 loops + poster JPGs → out/kairo-loop-*.mp4/jpg
npm run typecheck
npm run studio      # preview
```

`npm run voiceover` reads `ELEVENLABS_API_KEY` and `ELEVENLABS_VOICE_ID` from `kairo-gpui-kit/.env` and never
prints them. Settings: `eleven_multilingual_v2`, stability 0.32, similarity 0.8, style 0.6, speaker boost on.
The whole script is one take, cut per scene by character alignment, and pauses over 0.75 s are shortened to
0.5 s. Without a key it falls back to the macOS `say` voice as a placeholder, and the word cues are empty.
`--normalize-only` re-levels the existing clips to −16 LUFS.

`npm run foley` voices the people in the room with ElevenLabs premade voices (the pastor is Brian; the murmur is
Sarah, George and Laura, mixed low and muffled). The key in `.env` allows text to speech only, not sound effects,
so typing, clicks, the key press and room tone are synthesised with ffmpeg filters.

Scene lengths come from the clip durations plus a lead, snapped to the beat (`src/timing.ts`). A render fails
if a voice clip overruns its scene.

## Files

- `src/voiceover.ts`: the script, one line per scene.
- `src/scenes.tsx`: ten scenes, each laid out separately for 16:9 and 9:16.
- `src/app.tsx`: the Operator window, lyric grid and projected slide.
- `src/photo.tsx`: the photo list, the camera move and grade, subtitles and sound cues.
- `src/ui.tsx`: captions, pointer, key caps and the wordmark.
- `scripts/`: the voiceover, foley, music, stills and web scripts.

## Sources of truth

- **Features:** this repository at v2.1.2 (535e16b). Checked 2026-12-07. `../kairo-presenter` is the old Electron app and is not a source.
- **Call to action:** the live kairopresenter.com, fetched 2026-12-07. Hero "Every screen in sync. Every verse on cue."; download section "Ready for Sunday? Download Kairo 2.0." The site shows no price, so the film makes no price claim.
- **Brand:**
  - Wordmark: `crates/kairo-ui-kit/assets/brand/kairo-wordmark.png`
  - Font: Inter (`crates/kairo-ui-kit/assets/fonts`, OFL)
  - Colours: sampled from the app capture and `crates/kairo-ui-kit/src/tokens.rs`
- **Scripture:** KJV, public domain. Isaiah 40:2, 40:29, 40:30 and 40:31.
- **Hymn:** "Blessed Assurance", Fanny Crosby, 1873, public domain. No CCLI-licensed lyrics.
- **Photographs:** Pexels, free licence (commercial use allowed, no attribution required; the people shown must not
  be presented as endorsing the product, and the film doesn't). Downloaded 2026-12-07 at 2400 px into
  `public/photos/<id>.jpg`; page: `https://www.pexels.com/photo/<id>/`.
  pastor 35506486, booth 1181326, hands on laptop 8036951, reader 12093922, choir 30550589 (Lagos), hall 38232286,
  congregation 8270597, Bible 32080727, young man with phone 37529285, worship 35388499, volunteer in a
  "MULTIMEDIA" vest 33137977. The volunteer and the booth shot are different people; neither is named on screen.
- **Music:** synthesised in `scripts/music.ts`, with no samples and no borrowed melody.

## Captured versus rebuilt

| Screen | Source |
|---|---|
| Operator, empty state (opening of scene 2) | Real capture of Kairo 2.1.2: `public/captures/operator-empty.png`, 2560 × 1600. The account avatar is covered by the film's "TA". |
| Operator with transcript, detections, live preview, queue, "No internet" | Rebuilt in React on the capture's geometry and colours. The labels are the app's own strings (`crates/ui-operator/src/booth/detected.rs`). |
| Lyrics slide grid | Rebuilt. Sections, colours and hotkey badges follow `crates/ui-lyrics/src/grid.rs`. |
| Questions panel | Rebuilt as a generic list. Not checked against the Engage page. |
| Service record with "Recap published" | Rebuilt. The labels come from `crates/ui-operator/src/booth/service.rs:857-875`. |
| Church, people, booth | Stock photographs (above), with a slow push-in and handheld drift. The projected wrong verse in the hook is an overlay, not in the photo. |
| Projector, stage display, livestream | Rebuilt; the livestream phone shows the pastor photo. The stage display shows next, clock and timer (`crates/kairo-domain/src/program.rs:243-259`). |

The live app could only be screenshotted, not clicked, in the session that made this film. Its populated
states were therefore rebuilt, not captured. To replace them, capture each flow from Kairo at 2× and swap
the rebuilds in `src/app.tsx`.

## Claims (checked 2026-12-07 against v2.1.2)

| Scene | Claim on screen or in voiceover | Evidence |
|---|---|---|
| turn | Kairo hears the spoken reference and stages the verse; one click sends it live | `crates/kairo-orchestrator/src/detector.rs:1-9`, `crates/kairo-stt/src/deepgram.rs:321`, changelog 2.0.1 (click a detected card to send it live) |
| turn | The card appears about a second after the reference, not instantly | Shown as 30 frames. Deepgram's `utterance_end_ms=1500` (`deepgram.rs:321`). The code has no end-to-end figure. |
| follow | Auto-follow moves to the next verse as it's read | `crates/ui-operator/src/booth/detected.rs:50,1026` |
| lyrics | One key brings back the chorus (C) | `crates/kairo-domain/src/lyrics/hotkeys.rs:62` (Chorus → C), `crates/ui-lyrics/src/grid.rs:24-28` |
| screens | One computer runs the main screen, a stage display and an NDI feed, each with its own content | `crates/ui-account/src/wizard.rs:713-714`, `crates/kairo-domain/src/program.rs:243-259`, `crates/kairo-domain/src/overlay_outputs.rs:15,21-27` |
| offline | KJV, BBE and BSB are built in and work without internet | `crates/kairo-domain/src/scripture/translations.rs:91-93,335`. "No internet" is the app's string (`detected.rs:206`). Listening needs internet, so the scene shows a manual search. |
| audience | Questions come to the booth, and the operator chooses what's shown | `crates/kairo-audience/src/lib.rs:1-13`. The wording is from the live site. |
| after | When the service ends, the recap goes to the church's dashboard | `crates/kairo-cloud/src/sermon_upload.rs:1`, `crates/ui-operator/src/booth/service.rs:857-875`. Needs sign-in and a confirmed email (`crates/kairo-cloud/src/session.rs:351`). Not called instant. |
| end | Download Kairo 2.0; macOS, Windows, Linux | Live site; `packaging/{macos,windows,linux}` |

Left out on purpose:
- lyrics following the singers by themselves (not built)
- listening offline
- any speed figure
- "instant" recaps
- prices
- Imagine (needs the church's own OpenAI key, and its current changes are unreleased)
- Syphon and DeckLink (macOS only)

Re-check this table before each export.
