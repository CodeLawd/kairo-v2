// Generates public/voiceover/<scene>.mp3, src/voiceover-durations.ts and src/voiceover-cues.ts (when each word
// starts inside its clip, so animation can land on the word that names it).
// With ELEVENLABS_API_KEY the whole script is read as ONE take, so it flows like a story, then cut per scene
// from ElevenLabs' character timestamps. Without a key, the macOS `say` voice reads each line as a placeholder.
// Run: npm run voiceover (reads ELEVENLABS_API_KEY and ELEVENLABS_VOICE_ID from the kairo-gpui-kit/.env; the key is never printed)
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { VOICEOVER } from "../src/voiceover.ts";

const outDir = "public/voiceover";
const key = process.env.ELEVENLABS_API_KEY;
const voiceId = process.env.ELEVENLABS_VOICE_ID ?? "JBFqnCBsd6RMkjVDRZzb";
const model = process.env.ELEVENLABS_MODEL ?? "eleven_multilingual_v2";
// Lower stability and more style give a looser, storyteller read than the default settings.
const settings = { stability: 0.32, similarity_boost: 0.8, style: 0.6, use_speaker_boost: true };
// Scenes are separated by a paragraph break so the voice takes a natural breath between them.
const SEP = "\n\n";

// Written to a temp folder first, so a failed call leaves the current clips untouched.
const work = mkdtempSync(join(tmpdir(), "kairo-vo-"));
const ff = (...args: string[]) => execFileSync("ffmpeg", ["-y", "-loglevel", "error", ...args]);

// One gain for every clip, so the read keeps its own dynamics: bring the whole narration to TARGET_LUFS (it sits
// well above the ducked music), with a limiter to catch peaks.
const TARGET_LUFS = -16;
function loudness(files: string[]) {
  // ebur128 prints its summary on stderr.
  const out = spawnSync("ffmpeg", ["-i", `concat:${files.join("|")}`, "-af", "ebur128", "-f", "null", "-"]).stderr.toString();
  return Number(out.match(/I:\s+(-?[\d.]+) LUFS\s*\n\s*Threshold/)![1]);
}
function normalize(dir: string) {
  const files = VOICEOVER.map(({ id }) => join(dir, `${id}.mp3`));
  const gain = TARGET_LUFS - loudness(files);
  for (const f of files) {
    ff("-i", f, "-af", `volume=${gain.toFixed(2)}dB,alimiter=limit=0.89:level=false`, "-b:a", "160k", `${f}.tmp.mp3`);
    renameSync(`${f}.tmp.mp3`, f);
  }
  console.log(`Narration gain ${gain >= 0 ? "+" : ""}${gain.toFixed(1)} dB to ${TARGET_LUFS} LUFS`);
}
if (process.argv.includes("--normalize-only")) {
  normalize(outDir);
  process.exit(0);
}

type Alignment = {
  characters: string[];
  character_start_times_seconds: number[];
  character_end_times_seconds: number[];
};

// Only a very long pause inside a line is shortened, to KEEP seconds, so natural breaths stay in the read.
const PAUSE = 0.75;
const KEEP = 0.5;

type Word = { w: string; t: number };
async function oneTake(): Promise<{ file: string; spans: [number, number][]; gaps: [number, number][][]; words: Word[][] }> {
  const text = VOICEOVER.map((v) => v.text).join(SEP);
  const res = await fetch(`https://api.elevenlabs.io/v1/text-to-speech/${voiceId}/with-timestamps`, {
    method: "POST",
    headers: { "xi-api-key": key!, "Content-Type": "application/json" },
    body: JSON.stringify({ text, model_id: model, voice_settings: settings }),
  });
  if (!res.ok) throw new Error(`ElevenLabs ${res.status}: ${await res.text()}`);
  const body = (await res.json()) as { audio_base64: string; alignment: Alignment };
  const file = join(work, "take.mp3");
  writeFileSync(file, Buffer.from(body.audio_base64, "base64"));
  const a = body.alignment;
  if (a.characters.join("") !== text) throw new Error("Timestamp alignment does not match the script text");
  // Map each line's character range to [start, end] seconds.
  const spans: [number, number][] = [];
  // Long silences between spoken letters (punctuation and spaces can carry the pause, so only letters count).
  const gaps: [number, number][][] = [];
  const words: Word[][] = [];
  let at = 0;
  for (const { text: line } of VOICEOVER) {
    spans.push([a.character_start_times_seconds[at]!, a.character_end_times_seconds[at + line.length - 1]!]);
    const lineGaps: [number, number][] = [];
    const lineWords: Word[] = [];
    let lastEnd = -1;
    for (let k = at; k < at + line.length; k++) {
      if (!/[\p{L}\p{N}]/u.test(a.characters[k]!)) continue;
      // First letter of a word: record the word and when it starts in the take.
      if (k === at || !/[\p{L}\p{N}'’]/u.test(a.characters[k - 1]!)) {
        const w = line.slice(k - at).match(/^[\p{L}\p{N}'’]+/u)![0];
        lineWords.push({ w: w.toLowerCase(), t: a.character_start_times_seconds[k]! });
      }
      const st = a.character_start_times_seconds[k]!;
      if (lastEnd >= 0 && st - lastEnd > PAUSE) lineGaps.push([lastEnd + KEEP / 2, st - KEEP / 2]);
      lastEnd = a.character_end_times_seconds[k]!;
    }
    gaps.push(lineGaps);
    words.push(lineWords);
    at += line.length + SEP.length;
  }
  return { file, spans, gaps, words };
}

// Trim trailing silence at -40 dB. The start is cut from the timestamps (0.08 s before the first letter), not by
// level, so word cues stay exact.
const tail = "areverse,silenceremove=start_periods=1:start_threshold=-40dB,areverse";
const trim = `silenceremove=start_periods=1:start_threshold=-40dB,${tail}`;
const durations: Record<string, number> = {};
const cues: Record<string, Word[]> = {};

if (key) {
  const { file, spans, gaps, words } = await oneTake();
  VOICEOVER.forEach(({ id }, i) => {
    const [start, end] = spans[i]!;
    // A little air either side of the line.
    const from = Math.max(0, start - 0.08);
    const to = Math.min(end + 0.25, spans[i + 1]?.[0] ?? end + 0.25);
    // Drop the middle of each long pause (times relative to the clip).
    const cut = gaps[i]!.map(([g0, g1]) => `between(t,${(g0 - from).toFixed(3)},${(g1 - from).toFixed(3)})`);
    const af = cut.length ? `aselect='not(${cut.join("+")})',asetpts=N/SR/TB,${tail}` : tail;
    ff("-ss", from.toFixed(3), "-to", to.toFixed(3), "-i", file, "-af", af, "-b:a", "160k", join(work, `${id}.mp3`));
    // A word's time in the clip: its time in the take, less the clip start and any pause removed before it.
    cues[id] = words[i]!.map(({ w, t }) => {
      const removed = gaps[i]!.filter(([, g1]) => g1 <= t).reduce((sum, [g0, g1]) => sum + (g1 - g0), 0);
      return { w, t: Number((t - from - removed).toFixed(3)) };
    });
    if (cut.length) console.log(`${id}: shortened ${cut.length} long pause(s)`);
  });
} else {
  for (const { id, text } of VOICEOVER) {
    const aiff = join(work, `${id}.aiff`);
    execFileSync("say", ["-v", process.env.SAY_VOICE ?? "Daniel", "-r", "172", "-o", aiff, text]);
    ff("-i", aiff, "-af", trim, "-ar", "44100", "-b:a", "160k", join(work, `${id}.mp3`));
  }
}

normalize(work);

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
for (const { id } of VOICEOVER) {
  const file = `${outDir}/${id}.mp3`;
  renameSync(join(work, `${id}.mp3`), file);
  const seconds = execFileSync("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", file]);
  durations[id] = Number(String(seconds).trim());
  console.log(`${id}: ${durations[id]!.toFixed(2)}s`);
}
rmSync(work, { recursive: true, force: true });
writeFileSync(
  "src/voiceover-cues.ts",
  `// Written by scripts/voiceover.ts: when each word starts, in seconds from the start of its clip (empty for the placeholder voice).\nexport const VO_CUES: Record<string, { w: string; t: number }[]> = ${JSON.stringify(cues)};\n`,
);
writeFileSync(
  "src/voiceover-durations.ts",
  `// Written by scripts/voiceover.ts: seconds of each voiceover clip.\nexport const VO_SECONDS: Record<string, number> = ${JSON.stringify(durations, null, 2)};\n`,
);
console.log(key ? `Voice: ElevenLabs ${voiceId} (${model}), one take` : "Voice: macOS say (placeholder)");
