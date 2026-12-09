import type { CSSProperties } from "react";
import { Img, Sequence, staticFile, useCurrentFrame } from "remotion";
import { Audio } from "@remotion/media";
import { font } from "./theme.ts";

// Stock photographs from Pexels (free licence, see README "Photographs"). People in them are models for the
// story, not Kairo users, and nothing on screen says they endorse it. `wide`/`tall` are object-position focus points.
export const PHOTOS = {
  pastor: { id: "35506486", wide: "50% 20%", tall: "50% 30%" },
  booth: { id: "1181326", wide: "50% 28%", tall: "50% 20%" },
  hands: { id: "8036951", wide: "50% 50%", tall: "86% 50%" },
  reader: { id: "12093922", wide: "50% 35%", tall: "72% 30%" },
  choir: { id: "30550589", wide: "50% 40%", tall: "60% 40%" },
  hall: { id: "38232286", wide: "50% 60%", tall: "40% 60%" },
  crowd: { id: "8270597", wide: "50% 40%", tall: "45% 40%" },
  bible: { id: "32080727", wide: "50% 50%", tall: "30% 50%" },
  asker: { id: "37529285", wide: "50% 24%", tall: "50% 22%" },
  worship: { id: "35388499", wide: "50% 35%", tall: "72% 30%" },
  volunteer: { id: "33137977", wide: "50% 14%", tall: "50% 18%" },
} as const;
export type PhotoName = keyof typeof PHOTOS;

/**
 * A photograph filling its box, with a slow push-in and a little handheld drift so it reads as a camera, not a
 * slide. `dim` darkens it under overlays.
 */
export function Photo({ name, tall = false, dim = 0, push = 0.08, style }: { name: PhotoName; tall?: boolean; dim?: number; push?: number; style?: CSSProperties }) {
  const frame = useCurrentFrame();
  const p = PHOTOS[name];
  const scale = 1.04 + push * Math.min(1, frame / 300);
  const x = Math.sin(frame / 41) * 5 + Math.sin(frame / 17 + 1) * 1.6;
  const y = Math.cos(frame / 53) * 4 + Math.sin(frame / 23) * 1.2;
  return (
    <div style={{ position: "absolute", inset: 0, overflow: "hidden", background: "#000", ...style }}>
      <Img
        src={staticFile(`photos/${p.id}.jpg`)}
        style={{ width: "100%", height: "100%", objectFit: "cover", objectPosition: tall ? p.tall : p.wide, scale: String(scale), translate: `${x}px ${y}px`, rotate: `${Math.sin(frame / 67) * 0.15}deg` }}
      />
      {/* A light grade: warm mids, darker corners. */}
      <div style={{ position: "absolute", inset: 0, background: "radial-gradient(120% 90% at 50% 45%, rgba(255,190,120,0.05), rgba(0,0,0,0.45))" }} />
      {dim ? <div style={{ position: "absolute", inset: 0, background: `rgba(8,10,14,${dim})` }} /> : null}
    </div>
  );
}

/** Words someone in the room says, as a film subtitle. */
export function Subtitle({ text, from, to, style }: { text: string; from: number; to: number; style?: CSSProperties }) {
  const frame = useCurrentFrame();
  if (frame < from || frame >= to) return null;
  return (
    <div style={{ position: "absolute", left: 0, right: 0, textAlign: "center", fontFamily: font, ...style }}>
      <span style={{ display: "inline-block", maxWidth: "80%", padding: "10px 22px", borderRadius: 10, background: "rgba(0,0,0,0.55)", color: "#fff", fontSize: 42, fontWeight: 500, lineHeight: 1.25 }}>{text}</span>
    </div>
  );
}

/** A sound from public/foley, `at` frames into the scene. */
export function Sfx({ name, at, volume = 1 }: { name: string; at: number; volume?: number }) {
  return (
    <Sequence from={at} layout="none">
      <Audio src={staticFile(`foley/${name}.mp3`)} volume={volume} />
    </Sequence>
  );
}
