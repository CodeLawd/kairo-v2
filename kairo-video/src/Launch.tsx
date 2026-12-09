import type { ComponentType } from "react";
import { Audio } from "@remotion/media";
import { linearTiming, TransitionSeries } from "@remotion/transitions";
import type { TransitionPresentation } from "@remotion/transitions";
import { fade } from "@remotion/transitions/fade";
import { slide } from "@remotion/transitions/slide";
import { wipe } from "@remotion/transitions/wipe";
import { AbsoluteFill, interpolate, Sequence, staticFile } from "remotion";
import { After, Audience, End, Follow, ForWho, Hook, Lyrics, Offline, Screens, Turn, type SceneProps } from "./scenes.tsx";
import { film } from "./theme.ts";
import { FPS, LAUNCH_FRAMES, SCENE_STARTS, TRANSITION } from "./timing.ts";
import { VOICEOVER, type SceneId } from "./voiceover.ts";
import { VO_SECONDS } from "./voiceover-durations.ts";

type AnyPresentation = TransitionPresentation<Record<string, unknown>>;
const f = () => fade() as AnyPresentation;
// Each scene and the transition into the next one (null = hard cut).
const SCENES: Record<SceneId, { Scene: ComponentType<SceneProps>; next: AnyPresentation | null }> = {
  hook: { Scene: Hook, next: null },
  turn: { Scene: Turn, next: f() },
  follow: { Scene: Follow, next: f() },
  lyrics: { Scene: Lyrics, next: wipe({ direction: "from-right" }) as AnyPresentation },
  screens: { Scene: Screens, next: f() },
  offline: { Scene: Offline, next: f() },
  audience: { Scene: Audience, next: f() },
  after: { Scene: After, next: slide({ direction: "from-bottom" }) as AnyPresentation },
  for_who: { Scene: ForWho, next: f() },
  end: { Scene: End, next: null },
};

const timeline = VOICEOVER.map((v, i) => {
  const start = SCENE_STARTS[v.id];
  const end = i + 1 < VOICEOVER.length ? SCENE_STARTS[VOICEOVER[i + 1]!.id] : LAUNCH_FRAMES;
  const { Scene, next } = SCENES[v.id];
  const voFrom = start + v.lead;
  const voFrames = Math.ceil(VO_SECONDS[v.id]! * FPS);
  // Fail the render rather than let a regenerated voiceover run into the next scene.
  if (voFrom + voFrames > end) throw new Error(`Voiceover "${v.id}" (${voFrames}f from ${voFrom}) overruns its scene (ends ${end})`);
  return { id: v.id, Scene, next, start, duration: end - start + (next ? TRANSITION : 0), voFrom, voFrames };
});

// Music sits under the voice: about 0.55 between lines, ducked to about 0.22 while someone is speaking.
function musicVolume(frame: number) {
  const duck = Math.max(
    0,
    ...timeline.map(({ voFrom, voFrames }) =>
      interpolate(frame, [voFrom - 6, voFrom, voFrom + voFrames, voFrom + voFrames + 10], [0, 1, 1, 0], {
        extrapolateLeft: "clamp",
        extrapolateRight: "clamp",
      }),
    ),
  );
  // The cold open is the room talking: the organ stays low under the pastor.
  const hook = interpolate(frame, [SCENE_STARTS.turn - 15, SCENE_STARTS.turn], [0.25, 0.55], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return Math.min(hook, 0.55 - 0.33 * duck);
}

export function Launch() {
  return (
    <AbsoluteFill style={{ background: film.night }}>
      <TransitionSeries>
        {timeline.flatMap(({ id, Scene, next, duration, start }) => [
          <TransitionSeries.Sequence key={id} name={id} durationInFrames={duration}>
            <Scene start={start} />
          </TransitionSeries.Sequence>,
          ...(next
            ? [
                <TransitionSeries.Transition
                  key={`${id}-out`}
                  presentation={next}
                  timing={linearTiming({ durationInFrames: TRANSITION })}
                />,
              ]
            : []),
        ])}
      </TransitionSeries>
      <Audio src={staticFile("music.mp3")} volume={musicVolume} />
      {/* The room under everything: air and a ceiling fan, gone by the end card. */}
      <Audio
        src={staticFile("foley/room.mp3")}
        loop
        volume={(f) => interpolate(f, [0, 20, SCENE_STARTS.end - 20, SCENE_STARTS.end], [0, 0.5, 0.5, 0], { extrapolateLeft: "clamp", extrapolateRight: "clamp" })}
      />
      {timeline.map(({ id, voFrom }) => (
        <Sequence key={id} name={`vo-${id}`} from={voFrom} layout="none">
          <Audio src={staticFile(`voiceover/${id}.mp3`)} />
        </Sequence>
      ))}
    </AbsoluteFill>
  );
}
