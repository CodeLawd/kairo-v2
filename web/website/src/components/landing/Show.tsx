"use client";

import { useEffect, useRef, useState } from "react";
import Image from "next/image";
import { Volume2, VolumeX } from "lucide-react";
import { createVoice, ENDS, HEARD, LANDS, VERSE } from "@/components/landing/sermonVoice";

/** What is on the big screen, in the order it arrives. */
const LIVE = ["title", "verse", "lyrics", "slide", "camera", "prompter", "imagine", "engage"] as const;
type Live = (typeof LIVE)[number];

const LINES = [
  ["Blessed assurance,", "Jesus is mine!"],
  ["O what a foretaste", "of glory divine!"],
];

const FEATURES: { live: Exclude<Live, "title">; name: string; body: string }[] = [
  {
    live: "verse",
    name: "Live Scripture",
    body: "Kairo listens to the sermon and finds the passage as it is read, quoted or paraphrased. Approve it with one click, or let it go up by itself.",
  },
  {
    live: "lyrics",
    name: "Songs and lyrics",
    body: "Put the words up line by line. Jump to any verse or chorus with one key, and add a second language underneath.",
  },
  {
    live: "slide",
    name: "Slides",
    body: "Import a PowerPoint or PDF and present it from Kairo. Pictures, fonts and effects stay as you designed them.",
  },
  {
    live: "camera",
    name: "Cameras and video",
    body: "Show a live camera full screen, side by side or picture in picture, with titles and Scripture over it.",
  },
  {
    live: "prompter",
    name: "Prompter",
    body: "Scroll a script on a screen that faces the speaker. Type it, paste it, or import it from Word or PDF.",
  },
  {
    live: "imagine",
    name: "Imagine: AI artwork",
    body: "Describe a background, a sermon graphic or a whole slide deck, and AI makes it for you to put on screen.",
  },
  {
    live: "engage",
    name: "Engage: Q&A and polls",
    body: "People scan a code to vote or ask a question from their phones. You choose what goes on screen.",
  },
];

/** One poll, as the room sees it. */
const POLL = [
  { answer: "Tuesday", share: 46 },
  { answer: "Wednesday", share: 31 },
  { answer: "Thursday", share: 23 },
];

/** The line under the screen, where it is not simply what the room sees. */
const UNDER: Partial<Record<Live, string>> = {
  prompter: "What the speaker sees",
  imagine: "What you describe, then what AI makes",
};

/** Three slides from one deck, drawn at whatever size they are given. */
const DECK = [
  <div key="1" className="deck-cover">
    <div>
      <b>Hope holds when plans change</b>
      <span>Romans 8, week three</span>
    </div>
    <Image src="/images/show-hall.jpg" alt="" fill sizes="30vw" />
  </div>,
  <div key="2" className="deck-points">
    <b>What Paul tells a tired church</b>
    <ul>
      <li>This pain is not the last word</li>
      <li>The Spirit helps us when we are weak</li>
      <li>Nothing can separate us from God’s love</li>
    </ul>
  </div>,
  <div key="3" className="deck-week">
    <b>This week</b>
    <span>Read Romans 8 aloud with someone in your house.</span>
  </div>,
];

const SCRIPT = [
  "Good morning, everyone.",
  "Before we open Romans 8, I want to ask you something.",
  "When did your plans last fall apart?",
  "Maybe it was a job. Maybe it was a phone call.",
  "Paul wrote to people who knew that feeling well.",
  "And he did not tell them to cheer up.",
  "He told them what holds.",
];

type Cue = Exclude<Live, "title" | "prompter" | "imagine" | "engage">;
const CUES: { live: Cue; name: string; now: string; next: string }[] = [
  { live: "verse", name: "Verse", now: "But they that wait upon the LORD shall renew their strength", next: "Isaiah 41:1" },
  { live: "lyrics", name: "Lyric", now: "Blessed assurance, Jesus is mine!", next: "O what a foretaste of glory divine!" },
  { live: "slide", name: "Slide", now: "Hope holds when plans change.", next: "What can separate us?" },
  { live: "camera", name: "Camera", now: "More than conquerors", next: "Offering video" },
];

/* The scroll timeline, in screen heights. */
const FILL_FROM = 0.06;
const FILLED = 1; // the headline covers everything
const CALL = 1.35; // the screen steps back into the dark room and the reader starts
const BACK = 0.75; // how long stepping back takes
const VERSE_BY = 2.75; // scrolled this far, the verse is up whether or not the reader got there
const CUTS = [0, CALL, 3.4, 4.6, 6.1, 7.4, 8.6, 9.9]; // where each scene starts to arrive
const HANDOVER = 0.2; // how far past its start a scene takes over; it then finishes arriving by itself
/* Moments inside a scene (the next lyric, the next slide), as a share of its stay. They also finish by themselves. */
const STEPS: Partial<Record<Live, number[]>> = { lyrics: [0.6], slide: [0.42, 0.7], camera: [0.6], imagine: [0.55], engage: [0.2] };
const OUT = 11.1;
const ZOOM_OUT = 0.9;
const LEAVE = OUT + ZOOM_OUT + 0.7; // the next section slides over from here
const TRAVEL = LEAVE + 1;

const clamp = (v: number): number => Math.min(1, Math.max(0, v));
const smooth = (v: number): number => v * v * (3 - 2 * v);
/** Closes the gap to a moving target at the same pace on any refresh rate, from wherever it is now. */
const follow = (from: number, to: number, ms: number, pace: number): number =>
  Math.abs(to - from) < 0.0005 ? to : to + (from - to) * Math.exp(-ms / pace);

type Scene = {
  live: Live;
  page: number;
  phase: "room" | "full" | "feature" | "lineup";
  settled: boolean;
  said: number;
  landed: boolean;
};

export function Show({ download }: { download: React.ReactNode }): React.ReactElement {
  const section = useRef<HTMLElement>(null);
  const pin = useRef<HTMLDivElement>(null);
  const room = useRef<HTMLDivElement>(null);
  const screen = useRef<HTMLDivElement>(null);
  const roomSlot = useRef<HTMLDivElement>(null);
  const featureSlot = useRef<HTMLDivElement>(null);
  const wallSlot = useRef<HTMLDivElement>(null);
  const intro = useRef<HTMLDivElement>(null);
  const layers = useRef<(HTMLDivElement | null)[]>([]);
  const [scene, setScene] = useState<Scene>({ live: "title", page: 0, phase: "room", settled: false, said: 0, landed: false });
  const [cue, setCue] = useState<Cue>("camera");
  const [sound, setSound] = useState(false);
  const cueNow = useRef(cue);
  const wake = useRef<(() => void) | null>(null);
  const toggleSound = useRef<((on: boolean) => void) | null>(null);

  useEffect(() => {
    cueNow.current = cue;
    wake.current?.();
  }, [cue]);

  useEffect(() => {
    const still = window.matchMedia("(prefers-reduced-motion: reduce)");
    const voice = createVoice();
    let frame = 0;
    let last = 0;
    let at = -1; // where the picture is; it follows the scroll position rather than copying it
    const shown: number[] = LIVE.map((_, i) => (i === 0 ? 1 : 0));
    const steps: number[] = LIVE.map(() => 0);
    let light = 1;
    let audible = false;
    let began: number | null = null; // when the reader started
    let arrived: number | null = null;
    let before = 0;

    const elapsed = (): number => (began === null ? 0 : (performance.now() - began) / 1000);
    const begin = (now: number): void => {
      began = now;
      if (audible) voice.play(elapsed);
    };

    const draw = (now: number): void => {
      frame = 0;
      const [sec, box, rm, scr, a, f, b, words] = [section, pin, room, screen, roomSlot, featureSlot, wallSlot, intro].map((r) => r.current);
      if (!sec || !box || !rm || !scr || !a || !f || !b || !words) return;
      const W = box.clientWidth;
      const H = box.clientHeight;
      const ms = last ? Math.min(64, now - last) : 16;
      last = now;

      const target = Math.min(TRAVEL + 0.2, Math.max(-0.2, -sec.getBoundingClientRect().top / H));
      at = at === -1 || still.matches ? target : follow(at, target, ms, 85);

      // The reader starts once someone slows down here, not when a menu link flies past.
      const flying = Math.abs(target - before) / ms > 0.003;
      before = target;
      const listening = target > CALL && target < CUTS[2] + 0.2;
      if (!listening) {
        arrived = null;
        if (began !== null && (target <= CALL || target > CUTS[2] + 0.2)) {
          voice.stop();
          if (target <= CALL - 0.2 || target > CUTS[3]) began = null;
        }
      } else if (began === null) {
        arrived = flying ? null : (arrived ?? now);
        if (arrived !== null && now - arrived > 160) begin(now);
      }
      const time = began === null ? 0 : elapsed();
      const landed = at > VERSE_BY || (began !== null && time >= LANDS);
      const reading = began !== null && time < ENDS && listening;

      let fill = smooth(clamp((at - FILL_FROM) / (FILLED - FILL_FROM)));
      let back = smooth(clamp((at - CALL) / BACK));
      let out = smooth(clamp((at - OUT) / ZOOM_OUT));
      if (still.matches) {
        fill = Math.round(fill);
        back = Math.round(back);
        out = Math.round(out);
      }

      // The screen is always laid out full size, then scaled down into its place, so its type stays
      // sharp at every step of the move. On tall windows it is also cropped to a wide screen.
      const tall = (H - Math.min(H, W * 0.625)) / 2;
      const place = (el: HTMLElement, crop: number): [number, number, number, number] => {
        const s = el.offsetWidth / W;
        return [s, el.offsetLeft, el.offsetTop - tall * crop * s, crop];
      };
      const whole: [number, number, number, number] = [1, 0, 0, 0];
      const [from, to, how] =
        out > 0 ? [place(f, 1), place(b, 1), out] : back > 0 ? [whole, place(f, 1), back] : [place(a, 0), whole, fill];
      const s = from[0] * (to[0] / from[0]) ** how;
      const k = Math.abs(to[0] - from[0]) < 0.001 ? how : (s - from[0]) / (to[0] - from[0]);
      const [x, y, crop] = [1, 2, 3].map((i) => from[i] + (to[i] - from[i]) * k);
      scr.style.transform = `translate(${x}px, ${y}px) scale(${s})`;
      scr.style.clipPath = crop && tall ? `inset(${tall * crop}px 0)` : "none";

      // Going in, the room grows around the screen by the same amount. Coming back, it is behind everything.
      if (back === 0) {
        const r = s / from[0];
        rm.style.transform = `translate(${x - a.offsetLeft * r}px, ${y - a.offsetTop * r}px) scale(${r})`;
      } else {
        const r = 1.3 - back * 0.2;
        rm.style.transform = `translate(${((1 - r) * W) / 2}px, ${((1 - r) * H) / 2}px) scale(${r})`;
      }

      // The photo fades to black as the headline grows, and stays dark behind the features.
      const dim = back === 0 ? 1 - fill : 0;
      light = follow(light, dim, ms, 90);
      rm.style.setProperty("--light", light.toFixed(3));
      const hello = 1 - clamp((at - 0.02) / 0.16);
      words.style.opacity = hello.toFixed(3);
      words.style.visibility = hello ? "visible" : "hidden";
      box.style.setProperty("--leave", clamp((at - LEAVE) / 0.9).toFixed(3));

      // Each scene lies on top of the one before it and arrives over it. On the line-up the cue
      // keys take over, and the same arrivals run forwards or backwards.
      const lineup = out > 0.02;
      const picked = LIVE.indexOf(cueNow.current);
      const during = (i: number): number => clamp((at - CUTS[i]) / ((CUTS[i + 1] ?? OUT) - CUTS[i]));
      let moving = false;
      const arrive = LIVE.map((_, i) => {
        if (i === 0) return 1;
        if (lineup) return i <= picked ? 1 : 0;
        if (i === 1) return at > CALL ? 1 : 0;
        return at >= CUTS[i] + HANDOVER ? 1 : 0;
      });
      arrive.forEach((to, i) => {
        shown[i] = still.matches ? to : follow(shown[i], to, ms, 130);
        if (shown[i] !== to) moving = true;
      });
      let top = 0;
      layers.current.forEach((layer, i) => {
        if (!layer) return;
        const step = lineup ? 0 : (STEPS[LIVE[i]] ?? []).filter((when) => during(i) >= when).length;
        steps[i] = still.matches ? step : follow(steps[i], step, ms, 150);
        if (steps[i] !== step) moving = true;
        layer.style.setProperty("--step", steps[i].toFixed(4));
        if (shown[i] > 0.5) top = i;
        layer.style.setProperty("--in", smooth(shown[i]).toFixed(4));
        layer.style.setProperty("--out", smooth(shown[i + 1] ?? 0).toFixed(4));
        layer.style.setProperty("--t", (lineup && i < 5 ? 0.2 : during(i)).toFixed(4));
        layer.style.visibility = shown[i] > 0 && !(shown[i + 1] === 1) ? "visible" : "hidden";
      });

      const said = landed && !reading ? 99 : [...HEARD, ...VERSE].filter(([, when]) => began !== null && time >= when).length;
      const next: Scene = {
        live: LIVE[top],
        page: Math.round(steps[3]),
        phase: lineup ? "lineup" : back > 0.5 ? "feature" : at > 0.9 ? "full" : "room",
        settled: out > 0.9,
        said,
        landed,
      };
      setScene((p) => ((Object.keys(next) as (keyof Scene)[]).every((key) => p[key] === next[key]) ? p : next));

      const waiting = listening && began === null;
      if (at !== target || moving || reading || waiting || light !== dim) ask();
      else last = 0;
    };
    const ask = (): void => {
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const hide = (): void => {
      if (document.hidden) voice.stop();
    };

    wake.current = ask;
    toggleSound.current = (on) => {
      audible = on;
      if (!on) return voice.stop();
      voice.unlock();
      // Turned on part-way through: start the reading again rather than joining mid-sentence.
      if (began !== null) begin(performance.now());
      ask();
    };
    ask();
    window.addEventListener("scroll", ask, { passive: true });
    window.addEventListener("resize", ask, { passive: true });
    document.addEventListener("visibilitychange", hide);
    return () => {
      cancelAnimationFrame(frame);
      voice.stop();
      window.removeEventListener("scroll", ask);
      window.removeEventListener("resize", ask);
      document.removeEventListener("visibilitychange", hide);
    };
  }, []);

  const { phase, live, said, landed } = scene;
  const now = CUES.find((c) => c.live === cue) ?? CUES[0];
  const layer = (i: number) => (el: HTMLDivElement | null): void => {
    layers.current[i] = el;
  };
  const canHear = phase === "feature" && live === "verse";
  const goTo = (i: number): void => {
    const top = (section.current?.getBoundingClientRect().top ?? 0) + window.scrollY;
    window.scrollTo({ top: top + (CUTS[i] + (i === 1 ? BACK + 0.1 : HANDOVER + 0.35)) * window.innerHeight });
  };

  return (
    <section ref={section} className="show" style={{ height: `${(1 + TRAVEL) * 100}svh` }} aria-labelledby="hero-title">
      <div id="product" className="show-anchor" style={{ top: `${(CALL + BACK) * 100}svh`, height: `${(OUT - CALL - BACK) * 100}svh` }} />
      <div id="screens" className="show-anchor" style={{ top: `${(OUT + ZOOM_OUT + 0.2) * 100}svh`, height: "100svh" }} />

      <div ref={pin} className="show-pin" data-phase={phase} data-settled={scene.settled}>
        <div ref={room} className="show-room">
          <Image src="/images/changelog-booth.jpg" alt="" fill priority sizes="100vw" />
        </div>
        <div ref={roomSlot} className="show-slot-room" />

        <div ref={intro} className="show-intro">
          <p>
            Built for churches. Kairo’s AI hears the verse being read and puts it
            on screen.
          </p>
          {download}
        </div>

        {/* What each part of Kairo is called, what it does, and where you are in the list */}
        <div className="show-features" inert={phase !== "feature"}>
          <ol>
            {FEATURES.map((f, i) => (
              <li key={f.live} data-on={live === f.live}>
                <h2>
                  <button type="button" aria-current={live === f.live ? "step" : undefined} onClick={() => goTo(i + 1)}>
                    {f.name}
                  </button>
                </h2>
                <div>
                  <p>{f.body}</p>
                </div>
              </li>
            ))}
          </ol>
          <div ref={featureSlot} className="show-slot-feature" />
          <div className="show-under">
            <p data-on={live !== "slide"}>{UNDER[live] ?? "What the room sees"}</p>
            <div className="show-strip" data-on={live === "slide"} aria-hidden="true">
              {DECK.map((slide, i) => (
                <div key={i} className="deck" data-on={scene.page === i}>
                  {slide}
                </div>
              ))}
            </div>
          </div>
        </div>

        {/* Every screen, standing on the same floor */}
        <div className="show-lineup" inert={phase !== "lineup"}>
          <header>
            <h2>Every screen gets its own view</h2>
            <p>
              Send one thing live and Kairo lays it out for each screen. Press a
              button below to try it.
            </p>
          </header>
          <div className="show-floor">
            <figure>
              <div ref={wallSlot} className="show-slot-wall" />
              <figcaption>Main screen</figcaption>
            </figure>
            <figure>
              <div className="show-lobby">
                <Image src="/images/show-hall.jpg" alt="" fill sizes="240px" />
                <p>
                  Welcome.
                  <br />
                  We start
                  <br />
                  at ten.
                </p>
              </div>
              <figcaption>Lobby TV</figcaption>
            </figure>
            <figure>
              <div className="show-stage" aria-live="polite">
                <p className="show-clock">
                  <span>10:42</span>
                  <span>04:59</span>
                </p>
                <p className="show-now">{now.now}</p>
                <p className="show-next">{now.next}</p>
              </div>
              <figcaption>Stage display</figcaption>
            </figure>
            <figure>
              <div className="show-phone">
                <Image src="/images/show-speaker.jpg" alt="" fill sizes="140px" />
                <p>{now.now}</p>
              </div>
              <figcaption>Livestream</figcaption>
            </figure>
          </div>
          <div className="show-cues">
            <div role="group" aria-label="Choose what goes live">
              {CUES.map((c) => (
                <button key={c.live} type="button" aria-pressed={cue === c.live} onClick={() => setCue(c.live)}>
                  {c.name}
                </button>
              ))}
            </div>
          </div>
        </div>

        {/* The big screen itself */}
        <div ref={screen} className="show-screen" data-live={live}>
          <div ref={layer(0)} className="show-layer show-title">
            <h1 id="hero-title">Presentation software that listens.</h1>
          </div>

          <div ref={layer(1)} className="show-layer show-verse" data-landed={landed || phase === "lineup"}>
            <div className="frame">
              <p className="show-spoken" aria-hidden="true">
                {HEARD.map(([word], i) => (
                  <span key={i} data-said={said > i}>
                    {word}{" "}
                  </span>
                ))}
              </p>
              <p className="show-scripture">
                {VERSE.map(([word], i) => (
                  <span key={i} data-said={said > HEARD.length + i || phase === "lineup"}>
                    {word}{" "}
                  </span>
                ))}
                <small>Isaiah 40:31</small>
              </p>
            </div>
          </div>

          <div ref={layer(2)} className="show-layer show-lyrics">
            <div className="frame">
              <Image src="/images/room-choir.jpg" alt="" fill sizes="60vw" />
              {LINES.map((line) => (
                <p key={line[0]}>
                  {line[0]}
                  <br />
                  {line[1]}
                </p>
              ))}
            </div>
          </div>

          <div ref={layer(3)} className="show-layer show-slide">
            <div className="frame">
              <div className="show-deck">
                {DECK.map((slide, i) => (
                  <div key={i} className="deck">
                    {slide}
                  </div>
                ))}
              </div>
            </div>
          </div>

          <div ref={layer(4)} className="show-layer show-camera">
            <div className="frame">
              <p className="show-beside">
                In all these things we are more than conquerors through him that
                loved us.
                <small>Romans 8:37</small>
              </p>
              <div className="show-feed">
                <Image src="/images/show-speaker.jpg" alt="A speaker facing a full auditorium of lights" fill sizes="60vw" />
              </div>
              <p className="show-bar">
                More than conquerors
                <small>Romans 8</small>
              </p>
            </div>
          </div>

          <div ref={layer(5)} className="show-layer show-prompter">
            <div className="frame">
              <div>
                {SCRIPT.map((line) => (
                  <p key={line}>{line}</p>
                ))}
              </div>
              <i />
            </div>
          </div>

          <div ref={layer(6)} className="show-layer show-imagine">
            <div className="frame">
              <Image src="/images/imagine-worship-bg.jpg" alt="" fill sizes="60vw" />
              <p className="show-described">Morning light through an empty church</p>
              <p className="show-sung">
                Great is thy faithfulness,
                <br />
                morning by morning
              </p>
            </div>
          </div>

          <div ref={layer(7)} className="show-layer show-engage">
            <div className="frame">
              <p>Which night suits your group?</p>
              <ul>
                {POLL.map((p) => (
                  <li key={p.answer} style={{ "--share": p.share } as React.CSSProperties}>
                    <span>{p.answer}</span>
                    <i />
                    <b>{p.share}%</b>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </div>

        <button
          type="button"
          className="show-sound"
          data-shown={canHear}
          inert={!canHear}
          aria-pressed={sound}
          aria-label="Sound"
          onClick={() => {
            toggleSound.current?.(!sound);
            setSound(!sound);
          }}
        >
          {sound ? <Volume2 aria-hidden="true" /> : <VolumeX aria-hidden="true" />}
          <span>{sound ? "Sound is on" : "Turn sound on"}</span>
        </button>
      </div>
    </section>
  );
}
