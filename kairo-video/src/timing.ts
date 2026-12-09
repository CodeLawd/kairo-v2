// Shared by the video and scripts/music.ts so cuts land on the beat. No Remotion imports: Node runs this too.
import { VO_SECONDS } from "./voiceover-durations.ts";
import { VOICEOVER, type SceneId } from "./voiceover.ts";

export const FPS = 30;
export const BPM = 84;
export const BEAT_FRAMES = (60 / BPM) * FPS;
export const BAR_SECONDS = (60 / BPM) * 4;
export const TRANSITION = 12;
const TAIL = 10; // frames of air after each line before the next scene starts

const beats = (frames: number) => Math.ceil(frames / BEAT_FRAMES);

// Each scene lasts long enough for its line, in whole beats. The hook and the scene before the end card are
// padded to whole bars, so the band comes in on "This Sunday" and the end card lands on a downbeat.
const lengthsInBeats = VOICEOVER.map((s) => beats(Math.max(s.min, s.lead + (VO_SECONDS[s.id] ?? 3) * FPS + TAIL)));
lengthsInBeats[0] = Math.ceil(lengthsInBeats[0]! / 4) * 4;
const beforeEnd = lengthsInBeats.length - 2;
const beatsBeforeEnd = lengthsInBeats.slice(0, -1).reduce((a, b) => a + b, 0);
lengthsInBeats[beforeEnd]! += Math.ceil(beatsBeforeEnd / 4) * 4 - beatsBeforeEnd;

export const SCENE_STARTS = {} as Record<SceneId, number>;
let beat = 0;
for (const [i, s] of VOICEOVER.entries()) {
  SCENE_STARTS[s.id] = Math.round(beat * BEAT_FRAMES);
  beat += lengthsInBeats[i]!;
}

export const LAUNCH_FRAMES = Math.round(beat * BEAT_FRAMES);
export const MUSIC_SECONDS = LAUNCH_FRAMES / FPS;
export const DROP_SECONDS = SCENE_STARTS.turn / FPS; // the band comes in when Kairo takes over
export const OUTRO_SECONDS = SCENE_STARTS.end / FPS;
