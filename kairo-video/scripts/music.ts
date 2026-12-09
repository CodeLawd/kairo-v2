// Synthesises an original, warm gospel-style bed (no samples, no vocals, no borrowed melody) to public/music.mp3:
// a soft organ pad and sparse keys under the hook, the band landing when Kairo takes over (bass, kick, a clap on
// two and four, shaker, electric-piano chords), and a held final chord under the end card. Tempo and cut points
// come from timing.ts. Run after the voiceover: npm run music
import { execFileSync } from "node:child_process";
import { rmSync, writeFileSync } from "node:fs";
import { BPM, DROP_SECONDS, MUSIC_SECONDS, OUTRO_SECONDS } from "../src/timing.ts";

const SR = 44100;
const N = Math.ceil(SR * MUSIC_SECONDS);
const L = new Float32Array(N);
const R = new Float32Array(N);
const BEAT = 60 / BPM;
const BAR = BEAT * 4;
const S16 = BEAT / 4;
const SWING = 0.1 * BEAT; // a gentle 12/8 lilt on the offbeats

let seed = 11;
const noise = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) * 2 - 1;
const mtof = (m: number) => 440 * 2 ** ((m - 69) / 12);
const at16 = (barStart: number, step: number) => barStart + step * S16 + (step % 2 ? SWING : 0);

function put(t: number, l: number, r = l) {
  const i = Math.round(t * SR);
  if (i >= 0 && i < N) {
    L[i] = L[i]! + l;
    R[i] = R[i]! + r;
  }
}

/** Drawbar organ: a few harmonics with a slow Leslie-style wobble. */
function organ(t0: number, len: number, notes: number[], vol = 0.016) {
  for (const [k, m] of notes.entries()) {
    const f = mtof(m);
    const pan = (k / Math.max(1, notes.length - 1)) * 1.2 - 0.6;
    for (let t = 0; t < len; t += 1 / SR) {
      const env = Math.min(1, t / 0.35) * Math.min(1, (len - t) / 0.5);
      const wob = 1 + 0.004 * Math.sin(2 * Math.PI * 5.8 * t);
      const ph = 2 * Math.PI * f * wob * t;
      const v = (Math.sin(ph) + 0.5 * Math.sin(2 * ph) + 0.25 * Math.sin(3 * ph) + 0.12 * Math.sin(4 * ph)) * env * vol;
      put(t0 + t, v * (1 - pan * 0.5), v * (1 + pan * 0.5));
    }
  }
}

/** Electric piano: a sine with a decaying bell partial. */
function keys(t0: number, midi: number, vol = 0.07, len = 1.6, pan = 0) {
  const f = mtof(midi);
  for (let t = 0; t < len; t += 1 / SR) {
    const env = Math.min(1, t / 0.004) * Math.exp(-t * 2.2) * Math.min(1, (len - t) / 0.08);
    const v = (Math.sin(2 * Math.PI * f * t) + 0.35 * Math.exp(-t * 9) * Math.sin(2 * Math.PI * f * 3.98 * t)) * env * vol;
    put(t0 + t, v * (1 - pan * 0.5), v * (1 + pan * 0.5));
  }
}

function bass(t0: number, midi: number, len: number, vol = 0.3) {
  const f = mtof(midi);
  for (let t = 0; t < len; t += 1 / SR) {
    const env = Math.min(1, t / 0.01) * Math.exp(-t * 1.6) * (t > len - 0.04 ? (len - t) / 0.04 : 1);
    put(t0 + t, Math.tanh(1.3 * (Math.sin(2 * Math.PI * f * t) + 0.25 * Math.sin(4 * Math.PI * f * t))) * env * vol);
  }
}

function kick(t0: number, vol = 0.38) {
  let phase = 0;
  for (let t = 0; t < 0.25; t += 1 / SR) {
    phase += (2 * Math.PI * (46 + 60 * Math.exp(-t * 28))) / SR;
    put(t0 + t, Math.sin(phase) * Math.exp(-t * 14) * vol);
  }
}

/** A soft hand clap: three quick noise bursts and a short tail. */
function clap(t0: number, vol = 0.09) {
  for (const d of [0, 0.011, 0.022]) {
    let prev = 0;
    for (let t = 0; t < (d === 0.022 ? 0.16 : 0.012); t += 1 / SR) {
      const x = noise();
      const v = (x - prev * 0.6) * Math.exp(-t * (d === 0.022 ? 22 : 200)) * vol;
      put(t0 + d + t, v * 0.95, v * 1.05);
      prev = x;
    }
  }
}

function shaker(t0: number, vol: number) {
  let prev = 0;
  for (let t = 0; t < 0.06; t += 1 / SR) {
    const x = noise();
    const v = (x - prev) * Math.min(1, t / 0.008) * Math.exp(-t * 60) * vol;
    put(t0 + t, v * 0.85, v * 1.15);
    prev = x;
  }
}

// I – vi7 – IV maj7 – V, in C: [bass root, chord voicing].
const CHORDS: [number, number[]][] = [
  [36, [60, 64, 67, 72]],
  [45, [57, 60, 64, 67]],
  [41, [57, 60, 64, 65]],
  [43, [55, 59, 62, 67]],
];
// Keys comp: [16th step, play the chord?]. Stabs on the "and" of one and three, a push into the next bar.
const COMP = [2, 6, 10, 14];
const BASS: [number, number, number][] = [
  // [16th step, semitones above root, length in 16ths]
  [0, 0, 5],
  [6, 7, 2],
  [8, 12, 3],
  [12, 10, 2],
  [14, 7, 2],
];

for (let bar = 0; bar * BAR < OUTRO_SECONDS - 0.01; bar++) {
  const t = bar * BAR;
  const [root, tones] = CHORDS[bar % 4]!;
  const intro = t < DROP_SECONDS - 0.01;
  organ(t, BAR + 0.05, tones.map((m) => m - 12), intro ? 0.011 : 0.014);
  if (intro) {
    // Sparse keys: one chord on the downbeat, a single high note answering.
    keys(t, tones[0]! + 12, 0.035, 2.2, -0.2);
    keys(t + 2.5 * BEAT, tones[2]! + 12, 0.025, 1.6, 0.3);
    continue;
  }
  for (const step of COMP) for (const [k, m] of tones.entries()) keys(at16(t, step), m, 0.03, 0.5, k / 2 - 0.75);
  for (const [step, semis, len] of BASS) bass(at16(t, step), root + semis, len * S16 * 0.92);
  kick(t);
  kick(at16(t, 7), 0.22);
  kick(t + 2 * BEAT, 0.3);
  clap(t + BEAT);
  clap(t + 3 * BEAT);
  for (let s = 0; s < 16; s += 2) shaker(at16(t, s + 1), 0.035);
}

// Lift into the drop: a rising run on the keys.
[67, 69, 72, 74].forEach((m, i) => keys(DROP_SECONDS - BEAT + i * (BEAT / 4), m, 0.05, 0.6, 0.2));
// Final chord under the end card.
kick(OUTRO_SECONDS, 0.42);
bass(OUTRO_SECONDS, 36, 3, 0.32);
[60, 64, 67, 71, 74].forEach((m, i) => keys(OUTRO_SECONDS + i * 0.05, m, 0.05, 4.5, i / 2 - 1));
organ(OUTRO_SECONDS, MUSIC_SECONDS - OUTRO_SECONDS - 0.3, [48, 55, 60, 64, 71], 0.014);

// Soft-clip, normalise to -1 dBFS and fade the last second.
let peak = 0;
for (let i = 0; i < N; i++) {
  L[i] = Math.tanh(L[i]! * 1.2);
  R[i] = Math.tanh(R[i]! * 1.2);
  peak = Math.max(peak, Math.abs(L[i]!), Math.abs(R[i]!));
}
const gain = 0.89 / peak;
const pcm = Buffer.alloc(44 + N * 4);
pcm.write("RIFF", 0);
pcm.writeUInt32LE(36 + N * 4, 4);
pcm.write("WAVEfmt ", 8);
pcm.writeUInt32LE(16, 16);
pcm.writeUInt16LE(1, 20);
pcm.writeUInt16LE(2, 22);
pcm.writeUInt32LE(SR, 24);
pcm.writeUInt32LE(SR * 4, 28);
pcm.writeUInt16LE(4, 32);
pcm.writeUInt16LE(16, 34);
pcm.write("data", 36);
pcm.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) {
  const fade = Math.min(1, (N - i) / SR);
  pcm.writeInt16LE(Math.round(L[i]! * gain * fade * 32767), 44 + i * 4);
  pcm.writeInt16LE(Math.round(R[i]! * gain * fade * 32767), 46 + i * 4);
}
writeFileSync("public/music.wav", pcm);
execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-i", "public/music.wav", "-b:a", "192k", "public/music.mp3"]);
rmSync("public/music.wav");
console.log(
  `public/music.mp3: ${MUSIC_SECONDS.toFixed(2)}s at ${BPM} BPM, band in at ${DROP_SECONDS.toFixed(2)}s, outro at ${OUTRO_SECONDS.toFixed(2)}s`,
);
