// Renders one still per scene in both formats to out/stills/, to check layout before a full render.
// Each still is taken late in its scene, once the scene's animation has settled. Run: npm run stills
import { mkdirSync } from "node:fs";
import { bundle } from "@remotion/bundler";
import { renderStill, selectComposition } from "@remotion/renderer";
import { LAUNCH_FRAMES, SCENE_STARTS } from "../src/timing.ts";
import { VOICEOVER } from "../src/voiceover.ts";

// Optional: a scene id, or comma-separated absolute frames (e.g. 380,1150) to spot-check mid-animation.
const arg = process.argv[2];
const frames = arg && /^[\d,]+$/.test(arg) ? arg.split(",").map(Number) : null;
const only = frames ? undefined : arg;
mkdirSync("out/stills", { recursive: true });
const serveUrl = await bundle({ entryPoint: new URL("../src/index.ts", import.meta.url).pathname });
for (const id of ["KairoWide", "KairoTall"]) {
  const composition = await selectComposition({ serveUrl, id });
  if (frames) {
    for (const frame of frames) {
      const output = `out/stills/${id === "KairoWide" ? "wide" : "tall"}-f${frame}.jpg`;
      await renderStill({ composition, serveUrl, frame, output, imageFormat: "jpeg", jpegQuality: 80 });
      console.log(output);
    }
    continue;
  }
  for (const [i, v] of VOICEOVER.entries()) {
    if (only && v.id !== only) continue;
    const start = SCENE_STARTS[v.id];
    const end = i + 1 < VOICEOVER.length ? SCENE_STARTS[VOICEOVER[i + 1]!.id] : LAUNCH_FRAMES;
    const frame = Math.round(start + (end - start) * 0.8);
    const output = `out/stills/${id === "KairoWide" ? "wide" : "tall"}-${String(i + 1).padStart(2, "0")}-${v.id}.jpg`;
    await renderStill({ composition, serveUrl, frame, output, imageFormat: "jpeg", jpegQuality: 80 });
    console.log(output, `frame ${frame}`);
  }
}
