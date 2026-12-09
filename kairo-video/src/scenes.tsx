import type { CSSProperties, ReactNode } from "react";
import { AbsoluteFill, interpolate, useCurrentFrame } from "remotion";
import { LyricsGrid, Operator, SlideArt, WIN, type Detection } from "./app.tsx";
import { FOLEY_SECONDS } from "./foley-durations.ts";
import { Photo, Sfx, Subtitle, type PhotoName } from "./photo.tsx";
import { cue } from "./cues.ts";
import { film, font, k } from "./theme.ts";
import { Caption, Chip, clamp, Key, Pointer, useEnter, usePop, useWide, Wordmark } from "./ui.tsx";

export type SceneProps = { start: number };

// Scripture is KJV (public domain). Hymn: "Blessed Assurance", Fanny Crosby, 1873 (public domain).
const V = {
  wrong: { reference: "Isaiah 40:2", text: "Speak ye comfortably to Jerusalem, and cry unto her, that her warfare is accomplished, that her iniquity is pardoned." },
  v29: { reference: "Isaiah 40:29", text: "He giveth power to the faint; and to them that have no might he increaseth strength." },
  v30: { reference: "Isaiah 40:30", text: "Even the youths shall faint and be weary, and the young men shall utterly fall:" },
  v31: {
    reference: "Isaiah 40:31",
    text: "But they that wait upon the LORD shall renew their strength; they shall mount up with wings as eagles; they shall run, and not be weary; and they shall walk, and not faint.",
  },
};

/** The Operator window floating over the shot, scaled to `width`. */
function Window({ children, width, x, y }: { children: ReactNode; width: number; x: number; y: number }) {
  const s = width / WIN.width;
  return (
    <div style={{ position: "absolute", left: x, top: y, width: WIN.width, height: WIN.height, scale: String(s), transformOrigin: "0 0", boxShadow: "0 40px 120px rgba(0,0,0,0.6)", borderRadius: 12 }}>
      {children}
    </div>
  );
}

/** Tall: the photo fills the top, fading into the dark where the caption and `below` sit. */
function TallShot({ photo, caption, below, captionTop = 830, photoHeight = 1060 }: { photo: PhotoName; caption: ReactNode; below?: ReactNode; captionTop?: number; photoHeight?: number }) {
  return (
    <AbsoluteFill style={{ background: film.night }}>
      <Photo name={photo} tall style={{ bottom: "auto", height: photoHeight }} />
      <div style={{ position: "absolute", left: 0, right: 0, top: photoHeight - 420, height: 420, background: `linear-gradient(transparent, ${film.night})` }} />
      <div style={{ position: "absolute", left: 0, top: captionTop }}>{caption}</div>
      {below}
    </AbsoluteFill>
  );
}

/** A projector screen hung in the room, showing `children`. */
function Projected({ children, x, y }: { children: ReactNode; x: number; y: number }) {
  return <div style={{ position: "absolute", left: x, top: y, boxShadow: "0 0 0 8px #1A1A1E, 0 0 90px rgba(160,200,255,0.25), 0 40px 80px rgba(0,0,0,0.6)" }}>{children}</div>;
}

/* ---------------------------------------------------------------- 1. Hook ---------------------------------------------------------------- */

// A cold open in the room: the pastor asks for the verse, the booth types, the wrong one goes up.
export function Hook(_: SceneProps) {
  const frame = useCurrentFrame();
  const wide = useWide();
  const sec = (name: string) => Math.ceil(FOLEY_SECONDS[name]! * 30);
  const said = 72;
  const typeAt = said + sec("pastor-turn") + 10;
  const wrongAt = typeAt + 66;
  const againAt = wrongAt + 70;
  const phase = frame < typeAt ? "hall" : frame < wrongAt ? "booth" : "wrong";
  const chip = useEnter(6);
  const search = <Operator status="Listening" query="Isaiah 40:2" queryAt={typeAt + 8} results={[{ ...V.wrong, at: typeAt + 40 }]} />;
  const caption = <Caption lines={["The wrong verse.", "The room waits."]} delay={wrongAt + 30} size={wide ? 64 : 72} scrim={wide} style={wide ? { left: 80, bottom: 170 } : { left: 70, top: 1250 }} />;
  const sound = (
    <>
      <Sfx name="pastor-turn" at={said} />
      <Sfx name="typing" at={typeAt + 6} volume={0.5} />
      <Sfx name="click" at={wrongAt - 4} volume={0.6} />
      <Sfx name="murmur" at={wrongAt + 14} volume={0.35} />
      <Sfx name="pastor-again" at={againAt} />
    </>
  );
  const lines = (top: number) => (
    <>
      <Subtitle text="“Church… turn with me to Isaiah 40, verse 29.”" from={said} to={typeAt} style={{ top }} />
      <Subtitle text="“Mm. Verse 29.”" from={againAt} to={againAt + sec("pastor-again") + 20} style={{ top }} />
    </>
  );
  let shot: ReactNode;
  if (phase === "hall") shot = <Photo name="pastor" tall={!wide} push={0.1} />;
  else if (phase === "booth")
    shot = wide ? (
      <AbsoluteFill style={{ background: "#05070B" }}>
        <Photo name="booth" style={{ right: "auto", width: 900 }} push={0.03} />
        <Window width={900} x={960} y={240}>
          {search}
        </Window>
      </AbsoluteFill>
    ) : (
      <TallShot photo="booth" caption={null} below={<Window width={880} x={100} y={1030}>{search}</Window>} />
    );
  else
    shot = (
      <AbsoluteFill>
        <Photo name="crowd" tall={!wide} dim={0.5} push={0.04} />
        <Projected x={wide ? 460 : 90} y={wide ? 70 : 380}>
          <SlideArt text={V.wrong.text} reference={V.wrong.reference} width={wide ? 1000 : 900} size={0.042} />
        </Projected>
        {caption}
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      {shot}
      {phase === "hall" ? <Chip style={{ left: wide ? 60 : 70, top: wide ? 60 : 280, opacity: chip }}>Sunday · 10:42</Chip> : null}
      {lines(wide ? 960 : 1480)}
      {sound}
    </AbsoluteFill>
  );
}

/* ---------------------------------------------------------------- 2. Turn ---------------------------------------------------------------- */

const heard = 40;
const staged = heard + 30; // about a second after the reference is spoken
export function Turn(_: SceneProps) {
  const wide = useWide();
  const click = Math.max(staged + 50, cue("turn", "clicks", 150));
  const det: Detection[] = [{ ...V.v29, at: staged, live: click }];
  const screen = (
    <Operator
      showCapture={interpolate(useCurrentFrame(), [14, 30], [1, 0], clamp)}
      lines={[
        { text: "Church, open your Bibles with me.", at: 16 },
        { text: "Turn with me to Isaiah 40, verse 29.", at: heard, hit: "Isaiah 40, verse 29" },
      ]}
      detections={det}
      liveSlide={V.v29}
      liveAt={click}
    >
      <Pointer from={[300, 600]} to={[560, 150]} move={staged + 6} at={click} />
    </Operator>
  );
  const caption = <Caption lines={["Kairo stages it.", "You send it."]} delay={click + 6} size={wide ? 60 : 72} style={wide ? { left: 1330, top: 120 } : { left: 70 }} />;
  const sound = <Sfx name="click" at={click} volume={0.6} />;
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="hands" dim={0.35} />
        <Window width={1180} x={80} y={140}>
          {screen}
        </Window>
        {caption}
        {sound}
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <TallShot photo="hands" caption={caption} below={<Window width={880} x={100} y={1030}>{screen}</Window>} />
      {sound}
    </AbsoluteFill>
  );
}

/* --------------------------------------------------------------- 3. Follow --------------------------------------------------------------- */

export function Follow(_: SceneProps) {
  const wide = useWide();
  const a = 40;
  const b = Math.max(a + 45, cue("follow", "next", 95));
  const det: Detection[] = [
    { ...V.v29, at: -10, live: -10, liveUntil: a, reading: [-10, a] },
    { ...V.v30, at: -10, live: a, liveUntil: b, reading: [a, b] },
    { ...V.v31, at: -10, live: b, reading: [b, 999] },
  ];
  const frame = useCurrentFrame();
  const slide = frame < a ? V.v29 : frame < b ? V.v30 : V.v31;
  const screen = (
    <Operator
      lines={[
        { text: "He giveth power to the faint…", at: -40 },
        { text: "Even the youths shall faint and be weary…", at: a - 8, hit: "Even the youths" },
        { text: "But they that wait upon the LORD…", at: b - 8, hit: "they that wait upon the LORD" },
      ]}
      detections={det}
      liveSlide={slide}
      liveAt={-10}
    />
  );
  const caption = <Caption lines={["Auto-follow moves", "with the reading."]} delay={b} size={wide ? 58 : 72} scrim={wide} style={wide ? { left: 60, top: 830 } : { left: 70 }} />;
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="reader" dim={0.15} />
        <Window width={1120} x={60} y={80}>
          {screen}
        </Window>
        {caption}
      </AbsoluteFill>
    );
  return <TallShot photo="reader" captionTop={820} caption={caption} below={<Window width={880} x={100} y={1030}>{screen}</Window>} />;
}

/* --------------------------------------------------------------- 4. Lyrics --------------------------------------------------------------- */

export function Lyrics(_: SceneProps) {
  const wide = useWide();
  const press = Math.max(40, cue("lyrics", "key", 80));
  const frame = useCurrentFrame();
  const chorus = frame >= press;
  const grid = (w: number, compact = false) => <LyricsGrid live={chorus ? 2 : 1} width={w} compact={compact} />;
  const caption = <Caption lines={["Back to the chorus?", "Press C."]} delay={press + 4} size={wide ? 58 : 72} scrim={wide} style={wide ? { left: 80, top: 70 } : { left: 70 }} />;
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="choir" />
        <div style={{ position: "absolute", left: 60, top: 540, opacity: useEnter(4) }}>{grid(640)}</div>
        <Key label="C" at={press} size={96} style={{ left: 640, top: 860 }} />
        {caption}
        <Sfx name="key" at={press} />
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <TallShot
        photo="choir"
        captionTop={880}
        caption={caption}
        below={
          <>
            <div style={{ position: "absolute", left: 60, top: 1050 }}>{grid(620, true)}</div>
            <Key label="C" at={press} size={110} style={{ left: 760, top: 1260 }} />
          </>
        }
      />
      <Sfx name="key" at={press} />
    </AbsoluteFill>
  );
}

/* --------------------------------------------------------------- 5. Screens -------------------------------------------------------------- */

function StageView({ text, next, width }: { text: string; next: string; width: number }) {
  return (
    <div style={{ width, height: (width * 9) / 16, background: "#000", fontFamily: font, color: "#fff", position: "relative", overflow: "hidden" }}>
      <div style={{ position: "absolute", left: width * 0.05, right: width * 0.05, top: width * 0.04, fontSize: width * 0.047, lineHeight: 1.25, fontWeight: 600 }}>{text}</div>
      <div style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: width * 0.1, background: "#16181D", display: "flex", alignItems: "center", gap: width * 0.03, padding: `0 ${width * 0.04}px`, fontSize: width * 0.03 }}>
        <span style={{ color: k.accentLight, fontWeight: 600 }}>NEXT</span>
        <span style={{ color: "#C9CCD2", flex: 1 }}>{next}</span>
        <span style={{ fontWeight: 600 }}>10:47</span>
        <span style={{ color: k.warn, fontWeight: 600 }}>24:10</span>
      </div>
    </div>
  );
}

function Device({ label, kind, children, x, y, at }: { label: string; kind: string; children: ReactNode; x: number; y: number; at: number }) {
  const p = usePop(at);
  return (
    <div style={{ position: "absolute", left: x, top: y, opacity: p, translate: `0px ${(1 - p) * 30}px`, fontFamily: font }}>
      {children}
      <div style={{ marginTop: 18, display: "flex", gap: 10, alignItems: "baseline", whiteSpace: "nowrap" }}>
        <span style={{ fontSize: 28, fontWeight: 600, color: k.text }}>{label}</span>
        <span style={{ fontSize: 22, color: k.sub }}>{kind}</span>
      </div>
    </div>
  );
}

export function Screens(_: SceneProps) {
  const wide = useWide();
  const frame = useCurrentFrame();
  const swap = Math.max(70, cue("screens", "computer", 120));
  const now = frame < swap ? V.v30 : V.v31;
  const flash = interpolate(frame, [swap, swap + 4, swap + 14], [0, 0.6, 0], clamp);
  const proj = (w: number) => (
    <div style={{ boxShadow: "0 0 0 10px #2C2C30, 0 30px 60px rgba(0,0,0,0.5)" }}>
      <SlideArt text={now.text} reference={now.reference} width={w} size={0.045} />
    </div>
  );
  const stage = (w: number) => (
    <div style={{ boxShadow: "0 0 0 10px #1D1D21, 0 30px 60px rgba(0,0,0,0.5)" }}>
      <StageView text={now.text} next={frame < swap ? "Isaiah 40:31" : "Hymn: Blessed Assurance"} width={w} />
    </div>
  );
  const stream = (w: number) => (
    // A phone on its side, watching the stream.
    <div style={{ position: "relative", padding: 12, borderRadius: 40, background: "#101114", boxShadow: "0 30px 60px rgba(0,0,0,0.5)" }}>
      <div style={{ borderRadius: 30, overflow: "hidden" }}>
        <div style={{ position: "relative", width: w * 2, height: w }}>
          <Photo name="pastor" push={0} />
          <div style={{ position: "absolute", left: w * 0.08, right: w * 0.08, bottom: w * 0.06, background: "rgba(10,13,20,0.86)", borderRadius: 8, padding: `${w * 0.03}px ${w * 0.05}px`, fontFamily: font, color: "#fff", fontSize: w * 0.052, lineHeight: 1.3 }}>
            {now.text.length > 90 ? `${now.text.slice(0, 88)}…` : now.text}
            <div style={{ fontSize: w * 0.04, color: "#BFD4F2", marginTop: 4, fontWeight: 600 }}>{now.reference}</div>
          </div>
          <div style={{ position: "absolute", left: 14, top: 12, background: k.red, color: "#fff", fontFamily: font, fontWeight: 700, fontSize: w * 0.045, padding: "2px 10px", borderRadius: 6 }}>LIVE</div>
        </div>
      </div>
    </div>
  );
  const caption = <Caption lines={["One computer.", "Every screen."]} delay={swap + 8} size={wide ? 60 : 76} style={wide ? { left: 80, top: 70 } : { left: 70 }} />;
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="hall" dim={0.72} />
        <Device label="Main Screen" kind="External display" x={80} y={250} at={6}>
          {proj(820)}
        </Device>
        <Device label="Stage" kind="Stage display" x={980} y={250} at={14}>
          {stage(520)}
        </Device>
        <Device label="Livestream" kind="NDI feed" x={980} y={640} at={22}>
          {stream(240)}
        </Device>
        <AbsoluteFill style={{ background: `rgba(128,190,255,${flash * 0.25})` }} />
        {caption}
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <Photo name="hall" tall dim={0.72} />
      <Device label="Main Screen" kind="External display" x={90} y={270} at={6}>
        {proj(900)}
      </Device>
      <div style={{ position: "absolute", left: 0, top: 860 }}>{caption}</div>
      <Device label="Stage" kind="Stage display" x={60} y={1080} at={14}>
        {stage(470)}
      </Device>
      <Device label="Livestream" kind="NDI feed" x={570} y={1080} at={22}>
        {stream(212)}
      </Device>
      <AbsoluteFill style={{ background: `rgba(128,190,255,${flash * 0.25})` }} />
    </AbsoluteFill>
  );
}

/* --------------------------------------------------------------- 6. Offline -------------------------------------------------------------- */

export function Offline(_: SceneProps) {
  const wide = useWide();
  const typeAt = 30;
  const resultAt = typeAt + 34;
  const click = resultAt + 26;
  const screen = (
    <Operator status="Offline" query="Isaiah 40:31" queryAt={typeAt} results={[{ ...V.v31, at: resultAt }]} liveSlide={V.v31} liveAt={click}>
      <Pointer from={[600, 700]} to={[900, 560]} move={resultAt} at={click} />
      <div style={{ position: "absolute", left: 423, top: 330, width: 320, textAlign: "center", fontFamily: font, opacity: useEnter(8) }}>
        <div style={{ fontSize: 14, fontWeight: 600, color: k.text }}>No internet</div>
        <div style={{ fontSize: 12, color: k.sub, marginTop: 4 }}>Built-in Bibles and your screens keep working.</div>
      </div>
    </Operator>
  );
  const caption = <Caption lines={["KJV, BBE and BSB", "are built in."]} delay={click} size={wide ? 58 : 72} scrim={wide} style={wide ? { left: 80, top: 820 } : { left: 70 }} />;
  const sound = (
    <>
      <Sfx name="typing" at={typeAt - 4} volume={0.45} />
      <Sfx name="click" at={click} volume={0.6} />
    </>
  );
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="bible" dim={0.25} />
        <Window width={1080} x={780} y={140}>
          {screen}
        </Window>
        {caption}
        {sound}
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <TallShot photo="bible" caption={caption} below={<Window width={880} x={100} y={1030}>{screen}</Window>} />
      {sound}
    </AbsoluteFill>
  );
}

/* -------------------------------------------------------------- 7. Audience -------------------------------------------------------------- */

const QUESTIONS = [
  { q: "Can we pray for students writing exams this week?", who: "Anonymous", votes: 12 },
  { q: "What does “wait upon the LORD” look like on a Monday?", who: "Chiamaka", votes: 9 },
  { q: "Will this sermon be shared online?", who: "Anonymous", votes: 4 },
];

function Questions({ show, width }: { show: number; width: number }) {
  const frame = useCurrentFrame();
  return (
    <div style={{ width, background: k.well, borderRadius: 14, padding: 18, boxSizing: "border-box", fontFamily: font, border: "1px solid rgba(255,255,255,0.08)" }}>
      <div style={{ fontSize: 20, fontWeight: 600, color: k.text, marginBottom: 12 }}>Questions</div>
      {QUESTIONS.map((x, i) => {
        const on = i === 1 && frame >= show;
        return (
          <div key={x.q} style={{ display: "flex", gap: 14, alignItems: "center", padding: 14, marginBottom: 10, borderRadius: 10, background: on ? k.accent : "#1C1E24", opacity: usePop(6 + i * 6) }}>
            <div style={{ width: 46, textAlign: "center", fontSize: 15, fontWeight: 600, color: on ? "#fff" : k.sub }}>▲ {x.votes}</div>
            <div style={{ flex: 1 }}>
              <div style={{ fontSize: 17, lineHeight: 1.35, color: on ? "#fff" : k.text }}>{x.q}</div>
              <div style={{ fontSize: 13, color: on ? "#E6EEFF" : k.faint, marginTop: 3 }}>{x.who}</div>
            </div>
            <div style={{ fontSize: 14, fontWeight: 600, color: on ? "#fff" : k.accentLight }}>{on ? "On screen" : "Show"}</div>
          </div>
        );
      })}
    </div>
  );
}

export function Audience(_: SceneProps) {
  const wide = useWide();
  const show = Math.max(50, cue("audience", "choose", 90));
  const frame = useCurrentFrame();
  const q = QUESTIONS[1]!;
  const caption = <Caption lines={["The room asks.", "You choose what’s shown."]} delay={show} size={wide ? 58 : 68} style={wide ? { left: 1000, top: 130 } : { left: 70 }} />;
  if (wide)
    return (
      <AbsoluteFill style={{ background: film.night }}>
        <Photo name="asker" style={{ right: "auto", width: 900 }} />
        <div style={{ position: "absolute", left: 1000, top: 420, scale: "1.3", transformOrigin: "0 0" }}>
          <Questions show={show} width={540} />
        </div>
        {caption}
        <Sfx name="click" at={show} volume={0.5} />
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <TallShot
        photo="asker"
        captionTop={870}
        caption={caption}
        below={
          <div style={{ position: "absolute", left: 60, top: 1060, scale: "1.3", transformOrigin: "0 0" }}>
            <Questions show={show} width={738} />
          </div>
        }
      />
      <Sfx name="click" at={show} volume={0.5} />
    </AbsoluteFill>
  );
}

/* --------------------------------------------------------------- 8. After ---------------------------------------------------------------- */

function ServiceRecord({ width, published }: { width: number; published: number }) {
  const frame = useCurrentFrame();
  const done = frame >= published;
  return (
    <div style={{ width, background: k.rail, borderRadius: 14, padding: 24, boxSizing: "border-box", fontFamily: font, border: "1px solid rgba(255,255,255,0.08)" }}>
      <div style={{ fontSize: 22, fontWeight: 600, color: k.text }}>Sunday Service</div>
      <div style={{ fontSize: 15, color: k.sub, marginTop: 6 }}>Ended 12:04 · Living Waters Chapel</div>
      <div style={{ display: "flex", alignItems: "center", gap: 10, marginTop: 20 }}>
        {["Scripture 9", "Songs 6", "Transcript"].map((t, i) => (
          <div key={t} style={{ fontSize: 14, fontWeight: 500, padding: "6px 12px", borderRadius: 8, background: i === 0 ? "#2E3138" : "transparent", color: i === 0 ? k.text : k.sub }}>
            {t}
          </div>
        ))}
        <div style={{ flex: 1 }} />
        <div style={{ fontSize: 14, fontWeight: 600, color: done ? k.accentLight : k.sub }}>{done ? "Recap published" : "Sending recap…"}</div>
        <div style={{ fontSize: 14, color: k.sub }}>Export</div>
      </div>
      {[V.v29, V.v30, V.v31].map((v) => (
        <div key={v.reference} style={{ marginTop: 12, padding: "10px 14px", borderRadius: 8, background: "#25272E", fontSize: 15, color: k.text }}>
          {v.reference} <span style={{ color: k.sub }}>KJV</span>
        </div>
      ))}
    </div>
  );
}

export function After(_: SceneProps) {
  const wide = useWide();
  const published = Math.max(40, cue("after", "dashboard", 90));
  const caption = <Caption lines={["Service ends.", "Recap published."]} delay={published + 4} size={wide ? 60 : 76} style={wide ? { left: 120, top: 380 } : { left: 70 }} />;
  if (wide)
    return (
      <AbsoluteFill>
        <Photo name="worship" dim={0.45} />
        <Sfx name="amen" at={0} volume={0.35} />
        <div style={{ position: "absolute", left: 860, top: 250, scale: String(1.4 + useEnter(0) * 0.05), transformOrigin: "0 0" }}>
          <ServiceRecord width={640} published={published} />
        </div>
        {caption}
      </AbsoluteFill>
    );
  return (
    <AbsoluteFill>
      <TallShot
        photo="worship"
        photoHeight={960}
        captionTop={760}
        caption={caption}
        below={
          <div style={{ position: "absolute", left: 60, top: 990, scale: "1.5", transformOrigin: "0 0" }}>
            <ServiceRecord width={640} published={published} />
          </div>
        }
      />
      <Sfx name="amen" at={0} volume={0.35} />
    </AbsoluteFill>
  );
}

/* -------------------------------------------------------------- 9. For who --------------------------------------------------------------- */

export function ForWho(_: SceneProps) {
  const wide = useWide();
  return (
    <AbsoluteFill>
      <Photo name="volunteer" tall={!wide} push={0.06} />
      <Caption lines={["Built for the booth,", "whoever’s in it."]} delay={20} size={wide ? 60 : 72} scrim style={wide ? { left: 80, bottom: 90 } : { left: 70, top: 1300 }} />
    </AbsoluteFill>
  );
}

/* ---------------------------------------------------------------- 10. End ---------------------------------------------------------------- */

export function End(_: SceneProps) {
  const wide = useWide();
  const mark = useEnter(4, 30);
  const line = useEnter(22);
  const cta = usePop(40);
  return (
    <AbsoluteFill style={{ background: `radial-gradient(80% 70% at 50% 45%, #1B2436, ${film.night})`, alignItems: "center", justifyContent: "center", fontFamily: font }}>
      <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: wide ? 34 : 44, translate: `0px ${wide ? 0 : -40}px` }}>
        <Wordmark height={wide ? 120 : 140} reveal={mark} />
        <div style={{ opacity: line, translate: `0px ${(1 - line) * 20}px`, textAlign: "center", color: k.text, fontSize: wide ? 54 : 64, fontWeight: 600, letterSpacing: "-0.03em", lineHeight: 1.12 }}>
          Every screen in sync.
          <br />
          Every verse on cue.
        </div>
        <div style={{ scale: String(cta), display: "flex", flexDirection: "column", alignItems: "center", gap: 16 }}>
          <div style={{ background: k.accentBtn, color: "#fff", fontSize: wide ? 34 : 40, fontWeight: 600, padding: "18px 40px", borderRadius: 14 }}>Download Kairo 2.0</div>
          <div style={{ color: k.text, fontSize: wide ? 32 : 38, fontWeight: 500 }}>kairopresenter.com</div>
          <div style={{ color: k.sub, fontSize: wide ? 24 : 28 }}>macOS · Windows · Linux</div>
        </div>
      </div>
    </AbsoluteFill>
  );
}
