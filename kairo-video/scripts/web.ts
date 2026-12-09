// Web loops for the landing page, from the full renders: muted, 1280 px on the long side, H.264 CRF 27,
// +faststart, each with a poster JPG taken from the screens scene (every output on screen). Run after `npm run render`.
// Run: npm run web
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { FPS, LAUNCH_FRAMES, SCENE_STARTS } from "../src/timing.ts";

const ff = (...args: string[]) => execFileSync("ffmpeg", ["-y", "-loglevel", "error", ...args], { stdio: "inherit" });
const posterAt = ((SCENE_STARTS.screens + (SCENE_STARTS.offline - SCENE_STARTS.screens) * 0.85) / FPS).toFixed(2);

for (const [cut, scale] of [
  ["16x9", "1280:-2"],
  ["9x16", "-2:1280"],
] as const) {
  const src = `out/kairo-launch-${cut}.mp4`;
  if (!existsSync(src)) throw new Error(`${src} is missing: run npm run render first`);
  const loop = `out/kairo-loop-${cut}.mp4`;
  ff(
    "-i", src,
    "-an",
    "-vf", `scale=${scale}:flags=lanczos`,
    "-c:v", "libx264", "-preset", "slow", "-crf", "27", "-pix_fmt", "yuv420p",
    "-movflags", "+faststart",
    loop,
  );
  ff("-ss", posterAt, "-i", src, "-frames:v", "1", "-vf", `scale=${scale}:flags=lanczos`, "-q:v", "3", `out/kairo-loop-${cut}-poster.jpg`);
  console.log(`${loop} + poster (${(LAUNCH_FRAMES / FPS).toFixed(1)}s, poster at ${posterAt}s)`);
}
