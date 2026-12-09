import type { CSSProperties, ReactNode } from "react";
import { Img, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from "remotion";
import { font, k } from "./theme.ts";

export const clamp = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;

/** Spring from 0 to 1 that starts `delay` frames into the current sequence. */
export function useEnter(delay = 0, damping = 200, mass = 1) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return spring({ frame: frame - delay, fps, config: { damping, mass } });
}

/** A pop with a slight overshoot, for cards. */
export function usePop(delay = 0) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return spring({ frame: frame - delay, fps, config: { damping: 12, stiffness: 140, mass: 0.7 } });
}

export function useWide() {
  const { width, height } = useVideoConfig();
  return width > height;
}

/**
 * One caption per scene, at most two short lines. On 9:16 it sits between the top 250 px and the bottom 320 px
 * that social apps cover; the caller passes `top` for that.
 */
export function Caption({
  lines,
  delay = 8,
  size,
  align = "left",
  color = k.text,
  scrim = false,
  style,
}: {
  lines: string[];
  delay?: number;
  size: number;
  align?: CSSProperties["textAlign"];
  color?: string;
  /** A dark backing for captions over the light hall. */
  scrim?: boolean;
  style?: CSSProperties;
}) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const shown = spring({ frame: frame - delay, fps, config: { damping: 18 } });
  const box: CSSProperties = scrim ? { padding: "20px 30px 16px", borderRadius: 20, background: `rgba(11,13,18,${0.8 * shown})` } : {};
  return (
    <div style={{ position: "absolute", textAlign: align, fontFamily: font, ...box, ...style }}>
      {lines.map((line, i) => {
        const p = spring({ frame: frame - delay - i * 5, fps, config: { damping: 18 } });
        return (
          <div key={i} style={{ overflow: "hidden", paddingBottom: "0.1em" }}>
            <div
              style={{
                translate: `0px ${(1 - p) * 110}%`,
                fontSize: size,
                lineHeight: 1.08,
                fontWeight: 600,
                letterSpacing: "-0.03em",
                color,
                whiteSpace: "nowrap",
                textShadow: "0 2px 24px rgba(0,0,0,0.45)",
              }}
            >
              {line}
            </div>
          </div>
        );
      })}
    </div>
  );
}

/** Small pill label over the art, e.g. a time stamp. */
export function Chip({ children, style }: { children: ReactNode; style?: CSSProperties }) {
  return (
    <div
      style={{
        position: "absolute",
        display: "flex",
        alignItems: "center",
        gap: 10,
        padding: "10px 18px",
        borderRadius: 999,
        background: "rgba(16,18,24,0.82)",
        border: "1px solid rgba(255,255,255,0.12)",
        color: k.text,
        fontFamily: font,
        fontWeight: 600,
        fontSize: 24,
        ...style,
      }}
    >
      {children}
    </div>
  );
}

/** The Kairo wordmark (crates/kairo-ui-kit/assets/brand/kairo-wordmark.png, off-white on dark). */
export function Wordmark({ height, reveal = 1 }: { height: number; reveal?: number }) {
  const w = (height * 1002) / 240;
  return (
    <div style={{ width: w, height, clipPath: `inset(0 ${(1 - Math.min(1, Math.max(0, reveal))) * 100}% 0 0)` }}>
      <Img src={staticFile("brand/kairo-wordmark.png")} style={{ width: w, height }} />
    </div>
  );
}

/** A mouse pointer that glides to (x, y) by frame `at`, then clicks. Coordinates in the parent's pixels. */
export function Pointer({ from, to, move, at }: { from: [number, number]; to: [number, number]; move: number; at: number }) {
  const frame = useCurrentFrame();
  const p = interpolate(frame, [move, at - 4], [0, 1], { ...clamp, easing: (t) => 1 - (1 - t) ** 3 });
  const x = from[0] + (to[0] - from[0]) * p;
  const y = from[1] + (to[1] - from[1]) * p;
  const press = interpolate(frame, [at - 3, at, at + 5], [1, 0.82, 1], clamp);
  const ring = interpolate(frame, [at, at + 14], [0, 1], clamp);
  return (
    <>
      {frame >= at && ring < 1 ? (
        <div
          style={{
            position: "absolute",
            left: x - 14 - ring * 16,
            top: y - 14 - ring * 16,
            width: 28 + ring * 32,
            height: 28 + ring * 32,
            borderRadius: 999,
            border: `3px solid rgba(128,190,255,${1 - ring})`,
          }}
        />
      ) : null}
      <svg
        width={26}
        height={34}
        viewBox="0 0 26 34"
        style={{ position: "absolute", left: x - 3, top: y - 2, scale: String(press), transformOrigin: "3px 2px" }}
      >
        <path d="M3 2 L3 27 L9.5 21 L14 31 L18.5 29 L14 19.5 L23 19.5 Z" fill="#fff" stroke="#111" strokeWidth={2} strokeLinejoin="round" />
      </svg>
    </>
  );
}

/** A key cap that presses down at frame `at`, for keyboard shortcuts. */
export function Key({ label, at, size = 72, style }: { label: string; at: number; size?: number; style?: CSSProperties }) {
  const frame = useCurrentFrame();
  const down = interpolate(frame, [at - 3, at, at + 8], [0, 1, 0], clamp);
  const show = useEnter(at - 20);
  return (
    <div
      style={{
        position: "absolute",
        width: size,
        height: size,
        borderRadius: size * 0.18,
        background: `linear-gradient(#3A3D45, #24262C)`,
        border: "1px solid rgba(255,255,255,0.18)",
        boxShadow: `0 ${8 - down * 6}px 0 #0D0E11, 0 ${14 - down * 8}px 24px rgba(0,0,0,0.5)`,
        translate: `0px ${down * 6}px`,
        color: k.text,
        fontFamily: font,
        fontWeight: 600,
        fontSize: size * 0.42,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        opacity: show,
        ...style,
      }}
    >
      {label}
    </div>
  );
}
