// Generates the room: people in it (ElevenLabs voices) and the sounds of the booth (synthesised with ffmpeg),
// into public/foley/<name>.mp3, plus src/foley-durations.ts.
// The API key here allows text to speech only (no sound effects), so typing, clicks and room tone are made locally.
// Run: npm run foley (reads ELEVENLABS_API_KEY from the kairo-gpui-kit/.env; the key is never printed)
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const key = process.env.ELEVENLABS_API_KEY;
if (!key) throw new Error("ELEVENLABS_API_KEY is not set (expected in ../.env)");
const out = "public/foley";
const work = mkdtempSync(join(tmpdir(), "kairo-foley-"));
const ff = (...args: string[]) => execFileSync("ffmpeg", ["-y", "-loglevel", "error", ...args]);

// ElevenLabs premade voices. The pastor is the one voice heard clearly; the others are the room.
const PASTOR = "nPczCjzI2devNBz1zQrb"; // Brian
const LINES: { name: string; voice: string; text: string; stability?: number }[] = [
  { name: "pastor-turn", voice: PASTOR, text: "Church… turn with me to Isaiah forty, verse twenty-nine." },
  { name: "pastor-again", voice: PASTOR, text: "Mm. Verse twenty-nine.", stability: 0.5 },
  { name: "m1", voice: "EXAVITQu4vr4xnSDxMaL", text: "Is that the one?" }, // Sarah
  { name: "m2", voice: "JBFqnCBsd6RMkjVDRZzb", text: "That's verse two." }, // George
  { name: "m3", voice: "FGY2WhTYpPnrIDTdsKH5", text: "Hmm." }, // Laura
  { name: "amen", voice: PASTOR, text: "Amen. Amen." },
];

async function speak({ name, voice, text, stability = 0.35 }: (typeof LINES)[number]) {
  const res = await fetch(`https://api.elevenlabs.io/v1/text-to-speech/${voice}`, {
    method: "POST",
    headers: { "xi-api-key": key!, "Content-Type": "application/json" },
    body: JSON.stringify({ text, model_id: "eleven_multilingual_v2", voice_settings: { stability, similarity_boost: 0.8, style: 0.5 } }),
  });
  if (!res.ok) throw new Error(`ElevenLabs ${res.status} for ${name}: ${await res.text()}`);
  writeFileSync(join(work, `${name}.raw.mp3`), Buffer.from(await res.arrayBuffer()));
}
for (const line of LINES) await speak(line);

const trim = "silenceremove=start_periods=1:start_threshold=-45dB,areverse,silenceremove=start_periods=1:start_threshold=-45dB,areverse";
// A church PA: a little low cut, a short slap off the back wall.
const hall = "highpass=f=120,aecho=0.8:0.5:60|140:0.25|0.15";
for (const name of ["pastor-turn", "pastor-again"]) ff("-i", join(work, `${name}.raw.mp3`), "-af", `${trim},${hall}`, "-ar", "44100", join(work, `${name}.mp3`));
// Murmur: three people a few rows back, overlapping, muffled.
ff(
  "-i", join(work, "m1.raw.mp3"), "-i", join(work, "m2.raw.mp3"), "-i", join(work, "m3.raw.mp3"),
  "-filter_complex",
  `[0]${trim},volume=0.8[a];[1]${trim},adelay=450|450,volume=0.9[b];[2]${trim},adelay=1300|1300,volume=0.6[c];` +
    `[a][b][c]amix=inputs=3:normalize=0,lowpass=f=2600,aecho=0.8:0.6:90|200:0.35|0.2`,
  "-ar", "44100", join(work, "murmur.mp3"),
);
ff("-i", join(work, "amen.raw.mp3"), "-af", `${trim},lowpass=f=3000,${hall}`, "-ar", "44100", join(work, "amen.mp3"));

// Room tone: low air and a ceiling fan's slow beat. 30 s, looped in the film.
ff("-f", "lavfi", "-i", "anoisesrc=color=brown:amplitude=0.5:d=30:seed=7", "-af", "lowpass=f=420,highpass=f=40,tremolo=f=2.3:d=0.25,volume=0.5", "-ar", "44100", join(work, "room.mp3"));

// One keystroke: a short filtered tick that dies in 25 ms, followed by silence up to `gap` seconds.
let seed = 11;
const rand = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
function keys(name: string, count: number, gapMin: number, gapMax: number, tone: number) {
  const parts = Array.from({ length: count }, (_, i) => {
    const gap = (gapMin + rand() * (gapMax - gapMin)).toFixed(3);
    const vol = (0.45 + rand() * 0.55).toFixed(2);
    return `anoisesrc=color=white:amplitude=0.9:d=${gap}:seed=${i + 3},highpass=f=${tone},lowpass=f=${tone * 4},afade=t=out:st=0:d=0.025,volume=${vol}[k${i}]`;
  });
  const inputs = Array.from({ length: count }, (_, i) => `[k${i}]`).join("");
  ff("-filter_complex", `${parts.join(";")};${inputs}concat=n=${count}:v=0:a=1`, "-ar", "44100", join(work, `${name}.mp3`));
}
keys("typing", 12, 0.08, 0.19, 1800);
keys("click", 1, 0.2, 0.2, 2400);
keys("key", 1, 0.3, 0.3, 900);

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const durations: Record<string, number> = {};
for (const name of ["pastor-turn", "pastor-again", "murmur", "amen", "room", "typing", "click", "key"]) {
  const file = join(out, `${name}.mp3`);
  ff("-i", join(work, `${name}.mp3`), "-b:a", "160k", file);
  durations[name] = Number(String(execFileSync("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", file])).trim());
  console.log(`${file}: ${durations[name]!.toFixed(2)}s`);
}
rmSync(work, { recursive: true, force: true });
writeFileSync("src/foley-durations.ts", `// Written by scripts/foley.ts: seconds of each clip in public/foley.\nexport const FOLEY_SECONDS: Record<string, number> = ${JSON.stringify(durations, null, 2)};\n`);
