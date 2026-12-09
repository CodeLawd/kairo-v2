// Word cues from the voiceover: the frame (from the start of a scene) at which the narrator says a word.
// Lets a card land on the word that names it. Falls back to a fixed frame for the placeholder voice.
import { VO_CUES } from "./voiceover-cues.ts";
import { VOICEOVER, type SceneId } from "./voiceover.ts";

const FPS = 30;

export function cue(scene: SceneId, word: string, fallback: number, nth = 0): number {
  const lead = VOICEOVER.find((v) => v.id === scene)!.lead;
  const hits = (VO_CUES[scene] ?? []).filter((c) => c.w === word.toLowerCase());
  const hit = hits[nth];
  return hit ? Math.round(lead + hit.t * FPS) : fallback;
}
