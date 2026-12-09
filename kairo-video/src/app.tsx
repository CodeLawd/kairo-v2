import type { CSSProperties, ReactNode } from "react";
import { Img, interpolate, staticFile, useCurrentFrame } from "remotion";
import { font, k } from "./theme.ts";
import { clamp, usePop } from "./ui.tsx";

// Kairo's Operator window, rebuilt at 1280 × 800 (the logical size of public/captures/operator-empty.png) so the
// rebuilt states line up with the real capture. Geometry is measured from that capture; labels are the app's
// own strings (crates/ui-operator/src/booth/detected.rs, crates/ui-shell). Everything that is not in the
// capture (detections, the queue, the live preview) is a rebuild of the real components' layout.
export const WIN = { width: 1280, height: 800 };

const RAIL = ["Operator", "Bible", "Lyrics", "Slides", "Imagine", "Engage", "Web", "Prompter", "More"] as const;

function Glyph({ kind, color }: { kind: string; color: string }) {
  const s = { fill: "none", stroke: color, strokeWidth: 1.8, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  const g: Record<string, ReactNode> = {
    Operator: <path d="M3 15 a9 9 0 0 1 18 0 Z" fill={color} />,
    Bible: (
      <>
        <rect x={5} y={3} width={14} height={18} rx={2} fill={color} />
        <path d="M12 7v7M9 10h6" stroke="#1D1F25" strokeWidth={1.8} />
      </>
    ),
    Lyrics: <path d="M9 18V5l11-2v13M9 18a3 3 0 1 1-3-3 3 3 0 0 1 3 3Zm11-2a3 3 0 1 1-3-3 3 3 0 0 1 3 3Z" fill={color} />,
    Slides: <path d="M3 4h18v12H3zM8 21l4-5 4 5" {...s} fill={color} />,
    Imagine: <circle cx={12} cy={12} r={8} fill={color} />,
    Engage: <path d="M4 5h12v9H8l-4 3Z M10 17h6l4 3v-9" {...s} fill={color} />,
    Web: (
      <>
        <circle cx={12} cy={12} r={9} {...s} />
        <path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18" {...s} />
      </>
    ),
    Prompter: <path d="M6 3h12v18H6zM9 8h6M9 12h6M9 16h4" {...s} />,
    More: (
      <>
        <circle cx={6} cy={12} r={1.6} fill={color} />
        <circle cx={12} cy={12} r={1.6} fill={color} />
        <circle cx={18} cy={12} r={1.6} fill={color} />
      </>
    ),
  };
  return (
    <svg width={22} height={22} viewBox="0 0 24 24">
      {g[kind]}
    </svg>
  );
}

const TOP_RIGHT = [
  { label: "Media", x: 584, color: "#F2A65A" },
  { label: "Looks", x: 641, color: "#E36F9E" },
  { label: "Live", x: 697, color: "#C9CDD4" },
  { label: "Audience", x: 775, color: "#5DC98A" },
  { label: "Stage", x: 837, color: "#A1A1AA" },
] as const;

/** The window chrome: traffic lights, rail and top bar. `page` selects a rail item. */
function Chrome({ page }: { page: (typeof RAIL)[number] }) {
  return (
    <>
      <div style={{ position: "absolute", left: 0, top: 0, width: 81, height: WIN.height, background: k.rail }} />
      <div style={{ position: "absolute", left: 81, top: 0, right: 0, height: 64, background: k.top, borderBottom: `1px solid ${k.well}` }} />
      {["#EC6A5E", "#F4BF4F", "#61C554"].map((c, i) => (
        <div key={c} style={{ position: "absolute", left: 17 + i * 19, top: 24, width: 12, height: 12, borderRadius: 12, background: c }} />
      ))}
      {RAIL.map((label, i) => {
        const on = label === page;
        const y = 73 + i * 58.6;
        return (
          <div
            key={label}
            style={{
              position: "absolute",
              left: 5,
              top: y,
              width: 71,
              height: 48,
              borderRadius: 8,
              background: on ? k.pill : "transparent",
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              justifyContent: "center",
              gap: 2,
              color: on ? k.green : "#B4B7BE",
              fontSize: 12,
              fontWeight: 500,
            }}
          >
            <Glyph kind={label} color={on ? k.green : "#C9CCD2"} />
            {label}
          </div>
        );
      })}
      <div
        style={{
          position: "absolute",
          left: 25,
          top: 708,
          width: 30,
          height: 30,
          borderRadius: 30,
          background: "#3A4A6B",
          color: k.text,
          fontSize: 12,
          fontWeight: 600,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        TA
      </div>
      <TopButton x={97} label="Search" color="#B7A6F5" />
      {TOP_RIGHT.map((b) => (
        <TopButton key={b.label} x={b.x} label={b.label} color={b.color} />
      ))}
      <TopButton x={1150} label="Clear" color="#E36F9E" />
      <div style={{ position: "absolute", left: 756, top: 0, width: 1, height: 64, background: k.well }} />
    </>
  );
}

function TopButton({ x, label, color }: { x: number; label: string; color: string }) {
  return (
    <div style={{ position: "absolute", left: x - 4, top: 9, width: 52, display: "flex", flexDirection: "column", alignItems: "center", gap: 3 }}>
      <div style={{ width: 44, height: 30, borderRadius: 15, background: k.pill, display: "flex", alignItems: "center", justifyContent: "center" }}>
        <div style={{ width: 12, height: 12, borderRadius: 4, border: `2px solid ${color}` }} />
      </div>
      <div style={{ fontSize: 11.5, color: "#D4D6DB", fontWeight: 500 }}>{label}</div>
    </div>
  );
}

/** A projected slide: verse or lyric text on the default dark Look, used for the preview and the room's screens. */
export function SlideArt({ text, reference, width, size = 0.055, style }: { text: string; reference?: string; width: number; size?: number; style?: CSSProperties }) {
  const h = (width * 9) / 16;
  return (
    <div
      style={{
        width,
        height: h,
        background: "radial-gradient(120% 90% at 50% 30%, #1B2436 0%, #0A0D14 70%)",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        padding: `0 ${width * 0.08}px`,
        boxSizing: "border-box",
        fontFamily: font,
        color: "#FFFFFF",
        textAlign: "center",
        overflow: "hidden",
        ...style,
      }}
    >
      <div style={{ fontSize: width * size, lineHeight: 1.3, fontWeight: 500, whiteSpace: "pre-line", textWrap: "balance" as CSSProperties["textWrap"] }}>{text}</div>
      {reference ? (
        <div style={{ marginTop: width * 0.03, fontSize: width * 0.028, fontWeight: 600, letterSpacing: "0.06em", color: "#BFD4F2" }}>
          {reference.toUpperCase()}
        </div>
      ) : null}
    </div>
  );
}

export type Detection = {
  reference: string;
  text: string;
  at: number; // frame it appears
  live?: number; // frame it goes on screen
  liveUntil?: number; // frame it leaves the screen
  reading?: [number, number]; // frames during which it is the verse being read
  source?: string;
};

function DetectedCard({ d, y }: { d: Detection; y: number }) {
  const frame = useCurrentFrame();
  const pop = usePop(d.at);
  const live = d.live !== undefined && frame >= d.live && frame < (d.liveUntil ?? Infinity);
  const reading = d.reading && frame >= d.reading[0] && frame < d.reading[1];
  const fill = live ? interpolate(frame, [d.live!, d.live! + 6], [0, 1], clamp) : 0;
  if (frame < d.at) return null;
  return (
    <div
      style={{
        position: "absolute",
        left: 419,
        top: y,
        width: 325,
        borderRadius: 10,
        padding: "11px 13px",
        boxSizing: "border-box",
        background: fill > 0 ? `rgba(59,130,247,${fill})` : "#1C1E24",
        border: `1px solid ${reading ? k.accent : "rgba(255,255,255,0.07)"}`,
        opacity: pop,
        translate: `0px ${(1 - pop) * 16}px`,
      }}
    >
      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
        <div style={{ fontSize: 14, fontWeight: 600, color: k.text }}>{d.reference}</div>
        <div style={{ fontSize: 11, color: live ? "#fff" : k.sub, fontWeight: 500 }}>KJV ▾</div>
        <div style={{ flex: 1 }} />
        {live ? (
          <div style={{ display: "flex", alignItems: "center", gap: 5, fontSize: 10.5, fontWeight: 600, color: "#fff" }}>
            <div style={{ width: 6, height: 6, borderRadius: 6, background: "#fff" }} />
            On screen
          </div>
        ) : reading ? (
          <div style={{ fontSize: 10.5, fontWeight: 600, color: "#fff", background: k.accent, borderRadius: 99, padding: "1px 7px" }}>Reading</div>
        ) : d.source ? (
          <div style={{ fontSize: 10.5, color: k.faint }}>{d.source}</div>
        ) : null}
      </div>
      <div style={{ marginTop: 6, fontSize: 12.5, lineHeight: 1.45, color: live ? "#fff" : "#C9CCD2" }}>{d.text}</div>
    </div>
  );
}

export type Line = { text: string; at: number; hit?: string };

/** The Operator page with live state. Anything left out shows the capture's empty state. */
export function Operator({
  lines = [],
  detections = [],
  liveSlide,
  liveAt = 0,
  status = "Listening",
  query,
  queryAt = 0,
  results = [],
  showCapture = 0,
  children,
}: {
  lines?: Line[];
  detections?: Detection[];
  liveSlide?: { text: string; reference: string };
  liveAt?: number;
  status?: "Listening" | "Offline";
  query?: string;
  queryAt?: number;
  results?: { reference: string; text: string; at: number }[];
  /** Opacity of the real capture laid over the rebuild (1 = only the capture). */
  showCapture?: number;
  /** Drawn on top, in window pixels (a pointer). */
  children?: ReactNode;
}) {
  const frame = useCurrentFrame();
  const shown = lines.filter((l) => frame >= l.at);
  const typed = query ? query.slice(0, Math.max(0, Math.floor((frame - queryAt) / 2))) : "";
  let y = 106;
  return (
    <div style={{ position: "relative", width: WIN.width, height: WIN.height, borderRadius: 12, overflow: "hidden", background: k.panel, fontFamily: font }}>
      <div style={{ position: "absolute", left: 81, top: 64, width: 326, bottom: 0, background: k.panel }} />
      <div style={{ position: "absolute", left: 407, top: 64, width: 349, bottom: 0, background: k.well }} />
      <div style={{ position: "absolute", left: 756, top: 64, right: 0, bottom: 0, background: k.rail }} />
      <Chrome page="Operator" />
      {/* Transcript */}
      <div style={{ position: "absolute", left: 97, top: 75, fontSize: 15, fontWeight: 600, color: k.text }}>Transcript</div>
      <div
        style={{
          position: "absolute",
          left: 300,
          top: 77,
          display: "flex",
          alignItems: "center",
          gap: 6,
          fontSize: 11.5,
          fontWeight: 500,
          color: status === "Offline" ? k.sub : k.text,
          background: k.pill,
          borderRadius: 99,
          padding: "3px 10px",
        }}
      >
        <div style={{ width: 7, height: 7, borderRadius: 7, background: status === "Offline" ? k.faint : k.green }} />
        {status}
      </div>
      <div style={{ position: "absolute", left: 97, top: 112, width: 292, display: "flex", flexDirection: "column", gap: 10 }}>
        {shown.slice(-9).map((l, i, arr) => {
          const fresh = interpolate(frame, [l.at, l.at + 8], [0, 1], clamp);
          const last = i === arr.length - 1;
          const parts = l.hit ? l.text.split(l.hit) : [l.text];
          const lit = l.hit ? interpolate(frame, [l.at + 10, l.at + 16], [0, 1], clamp) : 0;
          return (
            <div key={l.at} style={{ fontSize: 13.5, lineHeight: 1.45, color: last ? k.text : k.sub, opacity: fresh }}>
              {parts[0]}
              {l.hit ? (
                <span style={{ background: `rgba(59,130,247,${0.35 * lit})`, borderRadius: 4, color: lit > 0.5 ? "#fff" : undefined }}>{l.hit}</span>
              ) : null}
              {parts[1] ?? ""}
            </div>
          );
        })}
      </div>
      {/* Detected */}
      <div style={{ position: "absolute", left: 423, top: 74, fontSize: 12.5, fontWeight: 500, color: k.text }}>Detected</div>
      <div style={{ position: "absolute", left: 572, top: 74, fontSize: 12.5, fontWeight: 500, color: k.text }}>Automation mode</div>
      <div style={{ position: "absolute", left: 677, top: 72, width: 34, height: 19, borderRadius: 19, background: k.pill }}>
        <div style={{ position: "absolute", left: 3, top: 3, width: 13, height: 13, borderRadius: 13, background: "#fff" }} />
      </div>
      {detections.map((d) => {
        const card = <DetectedCard key={d.reference} d={d} y={y} />;
        if (frame >= d.at) y += 104;
        return card;
      })}
      {/* Live column */}
      <div style={{ position: "absolute", left: 767, top: 74, fontSize: 12.5, fontWeight: 500, color: k.text }}>Live</div>
      <div style={{ position: "absolute", left: 767, top: 96, width: 431, height: 243, background: k.live, borderRadius: 6, overflow: "hidden" }}>
        {liveSlide && frame >= liveAt ? (
          <div style={{ opacity: interpolate(frame, [liveAt, liveAt + 5], [0, 1], clamp) }}>
            <SlideArt text={liveSlide.text} reference={liveSlide.reference} width={431} size={0.042} />
          </div>
        ) : (
          <div style={{ position: "absolute", inset: 0, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 4 }}>
            <div style={{ fontSize: 13, fontWeight: 600, color: k.text }}>Nothing is live</div>
            <div style={{ fontSize: 11, color: k.sub }}>Send a verse or click a background</div>
          </div>
        )}
      </div>
      <div style={{ position: "absolute", left: 767, top: 381, width: 431, height: 22, borderRadius: 6, border: `1px solid ${k.fieldLine}`, fontSize: 13, color: k.text, padding: "1px 8px", boxSizing: "border-box" }}>
        Main Screen
      </div>
      <div style={{ position: "absolute", left: 756, top: 411, width: 524, height: 42, display: "flex" }}>
        {["Scripture", "Audio", "Timers", "Messages", "Props", "Video"].map((t, i) => (
          <div key={t} style={{ flex: 1, display: "flex", alignItems: "flex-end", justifyContent: "center", paddingBottom: 6, fontSize: 11.5, fontWeight: 500, color: i === 0 ? "#fff" : "#D4D6DB", background: i === 0 ? k.accent : "#18181B" }}>
            {t}
          </div>
        ))}
      </div>
      <div style={{ position: "absolute", left: 771, top: 465, width: 423, height: 33, borderRadius: 7, border: `1px solid ${k.fieldLine}`, background: k.panel, display: "flex", alignItems: "center", padding: "0 10px", fontSize: 13.5, color: typed ? k.text : k.sub, boxSizing: "border-box" }}>
        {typed ? (
          <>
            {typed}
            <span style={{ width: 1.5, height: 16, background: k.text, marginLeft: 1, opacity: Math.floor(frame / 8) % 2 }} />
          </>
        ) : (
          "⌕  John 3:16 · or “love is patient”"
        )}
      </div>
      <div style={{ position: "absolute", left: 767, top: 515, fontSize: 10.5, fontWeight: 600, letterSpacing: "0.04em", color: k.sub }}>QUEUE</div>
      {results.filter((r) => frame >= r.at).map((r, i) => (
        <div key={r.reference} style={{ position: "absolute", left: 767, top: 538 + i * 56, width: 431, padding: "8px 10px", boxSizing: "border-box", borderRadius: 8, background: "#25272E" }}>
          <div style={{ fontSize: 12.5, fontWeight: 600, color: k.text }}>{r.reference} <span style={{ color: k.sub, fontWeight: 500 }}>KJV</span></div>
          <div style={{ fontSize: 11.5, color: k.sub, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>{r.text}</div>
        </div>
      ))}
      {showCapture > 0 ? (
        <>
          <Img src={staticFile("captures/operator-empty.png")} style={{ position: "absolute", inset: 0, width: WIN.width, height: WIN.height, opacity: showCapture }} />
          {/* The capture's account avatar shows the developer's initials; cover it with the film's operator. */}
          <div style={{ position: "absolute", left: 22, top: 705, width: 36, height: 36, borderRadius: 36, background: k.rail }} />
          <div style={{ position: "absolute", left: 25, top: 708, width: 30, height: 30, borderRadius: 30, background: "#3A4A6B", color: k.text, fontSize: 12, fontWeight: 600, display: "flex", alignItems: "center", justifyContent: "center" }}>TA</div>
        </>
      ) : null}
      {children}
    </div>
  );
}

/** A song in the Lyrics page's slide grid: every slide in view, the section's hotkey on its first card. */
export function LyricsGrid({ live, width = 760, compact = false }: { live: number; width?: number; compact?: boolean }) {
  const sections = [
    { label: "Verse 1", key: "1", color: "#5B8DEF", slides: ["Blessed assurance, Jesus is mine!\nO what a foretaste of glory divine!", "Heir of salvation, purchase of God,\nBorn of His Spirit, washed in His blood."] },
    { label: "Chorus", key: "C", color: "#E36F9E", slides: ["This is my story, this is my song,\nPraising my Saviour all the day long;", "This is my story, this is my song,\nPraising my Saviour all the day long."] },
    { label: "Verse 2", key: "2", color: "#5B8DEF", slides: ["Perfect submission, perfect delight,\nVisions of rapture now burst on my sight;"] },
  ];
  if (compact) sections.pop();
  let n = -1;
  const card = (width - 48) / 2;
  return (
    <div style={{ width, background: k.well, borderRadius: 12, padding: 16, boxSizing: "border-box", fontFamily: font, border: "1px solid rgba(255,255,255,0.08)" }}>
      <div style={{ fontSize: 17, fontWeight: 600, color: k.text }}>Blessed Assurance</div>
      <div style={{ fontSize: 12, color: k.sub, marginBottom: 10 }}>Fanny Crosby, 1873 · public domain</div>
      {sections.map((s) => (
        <div key={s.label} style={{ marginBottom: 10 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, fontWeight: 600, color: s.color, marginBottom: 6 }}>
            <div style={{ border: `1px solid ${s.color}`, borderRadius: 4, padding: "0 5px", fontSize: 11 }}>{s.key}</div>
            {s.label}
          </div>
          <div style={{ display: "flex", gap: 16, flexWrap: "wrap" }}>
            {s.slides.map((t) => {
              n += 1;
              const on = n === live;
              return (
                <div key={t} style={{ width: card, height: card * 0.34, borderRadius: 7, background: on ? k.accent : "#1C1E24", borderLeft: `4px solid ${s.color}`, padding: "8px 10px", boxSizing: "border-box", fontSize: card * 0.036, lineHeight: 1.4, color: on ? "#fff" : "#C9CCD2", whiteSpace: "pre-line" }}>
                  {t}
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}

