import { Composition } from "remotion";
import { Launch } from "./Launch.tsx";
import { FPS, LAUNCH_FRAMES } from "./timing.ts";

// One timeline, two cuts: every scene lays itself out for the frame it is given.
export function Root() {
  return (
    <>
      <Composition id="KairoWide" component={Launch} durationInFrames={LAUNCH_FRAMES} fps={FPS} width={1920} height={1080} />
      <Composition id="KairoTall" component={Launch} durationInFrames={LAUNCH_FRAMES} fps={FPS} width={1080} height={1920} />
    </>
  );
}
