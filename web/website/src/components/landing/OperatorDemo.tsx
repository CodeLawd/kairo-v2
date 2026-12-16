"use client";

import { useEffect, useRef, useState } from "react";
import Image from "next/image";

const SENTENCE_1 =
  "…and that is the heart of the gospel. For God so loved the world that he gave his only Son,".split(
    " ",
  );
const SENTENCE_2 =
  "and whoever believes in him should not perish. Turn with me to Romans five, verse eight.".split(
    " ",
  );

const WORD_MS = 190;
const T1 = 300;
const JOHN_END = SENTENCE_1.indexOf("world") + 1;
const D1 = T1 + JOHN_END * WORD_MS + 500;
const COUNTDOWN_MS = 3000;
const L1 = D1 + COUNTDOWN_MS;
const T2 = T1 + SENTENCE_1.length * WORD_MS + 350;
const D2 = T2 + SENTENCE_2.length * WORD_MS + 400;
const M = D2 + 900;
const C2 = M + 1100;
const L2 = C2 + 150;
const END = C2 + 3600;
const LOOP = END + 700;
const SETTLED = L2 + 1000;

const SLIDES = {
  john: {
    reference: "John 3:16 (KJV)",
    text: "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.",
  },
  romans: {
    reference: "Romans 5:8 (KJV)",
    text: "But God commendeth his love toward us, in that, while we were yet sinners, Christ died for us.",
  },
} as const;

const STEPS = [
  {
    name: "Listening",
    detail:
      "Take a feed from your sound desk, even one Dante channel. Kairo transcribes it as the preacher speaks.",
  },
  {
    name: "Verse staged",
    detail:
      "The passage appears in your chosen translation and waits for the operator.",
  },
  {
    name: "On screen",
    detail:
      "Click the card to show it, or let Kairo send it after a short countdown you can stop.",
  },
] as const;

const STEP_AT = [T1 + 1800, D1 + 900, L2 + 700] as const;

const clamp = (v: number, lo = 0, hi = 1): number =>
  Math.min(hi, Math.max(lo, v));
const ease = (p: number): number => 1 - Math.pow(1 - p, 3);

export function OperatorDemo(): React.ReactElement {
  const rootRef = useRef<HTMLElement | null>(null);
  const [t, setT] = useState(0);
  const [paused, setPaused] = useState(false);

  const jumpRef = useRef<(at: number) => void>(() => {});
  const pausedRef = useRef(false);

  useEffect(() => {
    pausedRef.current = paused;
  }, [paused]);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const reduce = window.matchMedia(
      "(prefers-reduced-motion: reduce)",
    ).matches;
    if (reduce) {
      setT(SETTLED);
      setPaused(true);
      jumpRef.current = (at: number): void => setT(at);
      return;
    }

    let visible = false;
    let start = performance.now();
    let currentT = 0;
    let timer: number | null = null;

    const tick = (): void => {
      if (pausedRef.current) return;
      const now = performance.now() - start;
      currentT = now % LOOP;
      setT(currentT);
    };
    const play = (): void => {
      if (timer !== null) return;
      start = performance.now() - currentT;
      tick();
      timer = window.setInterval(tick, 80);
    };
    const pause = (): void => {
      if (timer === null) return;
      window.clearInterval(timer);
      timer = null;
    };

    jumpRef.current = (at: number): void => {
      currentT = at;
      start = performance.now() - at;
      setT(at);
    };

    const observer = new IntersectionObserver(
      ([entry]) => {
        visible = entry.isIntersecting;
        if (visible) play();
        else pause();
      },
      { threshold: 0.2 },
    );
    observer.observe(root);
    return () => {
      pause();
      observer.disconnect();
    };
  }, []);

  const words1 = clamp(
    Math.floor((t - T1) / WORD_MS) + 1,
    0,
    SENTENCE_1.length,
  );
  const words2 = clamp(
    Math.floor((t - T2) / WORD_MS) + 1,
    0,
    SENTENCE_2.length,
  );
  const speaking =
    (t >= T1 && t < T1 + SENTENCE_1.length * WORD_MS) ||
    (t >= T2 && t < T2 + SENTENCE_2.length * WORD_MS);
  const level = speaking
    ? 0.45 + 0.55 * Math.abs(Math.sin(t / 95) * Math.sin(t / 41 + 1))
    : 0.08;
  const johnHeard = t >= D1;
  const romansHeard = t >= D2;
  const live: keyof typeof SLIDES | null =
    t >= L2 ? "romans" : t >= L1 ? "john" : null;
  const countdown = Math.ceil((L1 - t) / 1000);
  const fading = t > END;
  const cursor = ease(clamp((t - M) / 900));
  const pressed = Math.abs(t - C2) < 180;
  const step = t < D1 ? 0 : t < L1 ? 1 : t < D2 ? 2 : t < L2 ? 1 : 2;

  return (
    <figure
      ref={rootRef}
      className="m-0 grid items-center gap-12 lg:grid-cols-[minmax(0,0.82fr)_minmax(0,1.18fr)] lg:gap-16"
      aria-label="Kairo operator demo showing live sermon transcription, automatic verse detection for John 3:16, and manual send for Romans 5:8"
    >
      {/* Left column: copy + step controls */}
      <div>
        <h2
          className="t-heading font-semibold text-[var(--dark-text)] text-balance"
          id="product-title"
        >
          Kairo hears the verse and has it ready.
        </h2>

        <p className="mt-5 max-w-[46ch] t-body leading-[1.58] text-[var(--dark-text-muted)] text-pretty">
          Kairo listens to the sermon as it happens. Name a verse or only
          paraphrase it, and the slide is waiting. Your operator sends it with
          one click.
        </p>

        <div className="mt-10 border-b border-[var(--dark-line)]">
          <ol className="flex flex-wrap items-center gap-6 t-sm">
            {STEPS.map(({ name }, i) => {
              const on = step === i;
              return (
                <li key={name}>
                  <button
                    type="button"
                    onClick={() => jumpRef.current(STEP_AT[i])}
                    aria-current={on ? "step" : undefined}
                    className={`landing-press relative min-h-11 pb-3 font-medium transition-colors duration-200 ${
                      on
                        ? "text-[var(--dark-text)]"
                        : "text-[var(--dark-text-muted)] hover:text-[var(--dark-text)]"
                    }`}
                  >
                    {name}
                    <span
                      aria-hidden="true"
                      className={`absolute inset-x-0 bottom-0 h-[2px] bg-[var(--accent-on-dark)] transition-opacity duration-200 ${
                        on ? "opacity-100" : "opacity-0"
                      }`}
                    />
                  </button>
                </li>
              );
            })}
          </ol>
        </div>

        <div className="mt-5 flex items-start justify-between gap-4">
          <p className="min-h-[3.2em] max-w-[44ch] t-body leading-[1.55] text-[var(--dark-text)]">
            {STEPS[step].detail}
          </p>
          <button
            type="button"
            onClick={() => setPaused((p) => !p)}
            aria-pressed={paused}
            className="landing-press min-h-11 shrink-0 px-2 t-sm font-medium text-[var(--dark-text-muted)] transition-colors hover:text-[var(--dark-text)]"
          >
            {paused ? "Play demo" : "Pause"}
          </button>
        </div>
      </div>

      {/* Right column: Operator stage preview */}
      <div
        className="overflow-hidden rounded-[var(--radius-stage)] border border-[var(--dark-line)] bg-[var(--dark-surface)] p-5 t-sm text-[var(--dark-text)] sm:p-6"
        aria-hidden="true"
      >
        <div
          className={`space-y-4 transition-opacity duration-300 ${
            fading ? "opacity-0" : "opacity-100"
          }`}
        >
          {/* Live Program Preview */}
          <div className="relative aspect-video overflow-hidden rounded-[var(--radius-panel)] bg-[var(--dark-bg)] ring-1 ring-[var(--dark-line)]">
            <Image
              src="/images/imagine-sermon-graphic.jpg"
              alt=""
              fill
              sizes="(min-width: 1024px) 48vw, 92vw"
              className="object-cover"
            />
            <div className="absolute inset-0 bg-black/45" />

            <Slide shown={live === null}>
              <p className="text-[clamp(18px,2vw,26px)] font-medium tracking-[-0.02em] text-white">
                The Heart of the Gospel
              </p>
              <p className="mt-1.5 t-sm text-[var(--dark-text-muted)]">
                Sermon title slide, John 3
              </p>
            </Slide>

            {(["john", "romans"] as const).map((key) => (
              <Slide key={key} shown={live === key}>
                <p className="max-w-[44ch] text-[clamp(14px,1.25vw,17px)] leading-[1.5] font-medium text-white">
                  {SLIDES[key].text}
                </p>
                <p className="mt-2.5 t-sm text-[var(--dark-text-muted)]">
                  {SLIDES[key].reference}
                </p>
              </Slide>
            ))}
          </div>

          {/* Live transcript + staged verse strip */}
          <div className="grid gap-3.5 sm:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)]">
            <div className="flex min-h-[132px] flex-col justify-between rounded-[var(--radius-panel)] border border-[var(--dark-line)] bg-[var(--dark-bg)] p-4">
              <div className="flex items-center justify-between t-sm text-[var(--dark-text-muted)]">
                <span>Live transcript</span>
                <Waveform level={level} t={t} />
              </div>
              <p className="mt-2.5 line-clamp-3 t-sm leading-[1.55] text-[var(--dark-text-muted)]">
                {SENTENCE_1.slice(0, words1).map((word, i) => {
                  const inMatch =
                    johnHeard &&
                    i >= SENTENCE_1.indexOf("God") &&
                    i < JOHN_END;
                  return (
                    <span
                      key={i}
                      className={
                        inMatch
                          ? "rounded-[3px] bg-[#1650E0]/40 px-0.5 text-white"
                          : undefined
                      }
                    >
                      {word}{" "}
                    </span>
                  );
                })}
                {SENTENCE_2.slice(0, words2).map((word, i) => {
                  const inMatch =
                    romansHeard && i >= SENTENCE_2.indexOf("Romans");
                  return (
                    <span
                      key={i}
                      className={
                        inMatch
                          ? "rounded-[3px] bg-[#1650E0]/40 px-0.5 text-white"
                          : "text-[var(--dark-text)]"
                      }
                    >
                      {word}{" "}
                    </span>
                  );
                })}
              </p>
            </div>

            <div className="flex min-h-[132px] flex-col justify-center rounded-[var(--radius-panel)] border border-[var(--dark-line)] bg-[var(--dark-bg)] p-4">
              {romansHeard ? (
                <div className="animate-[demo-card-in_.3s_cubic-bezier(.22,1,.36,1)]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="t-sm font-semibold text-white">
                      {SLIDES.romans.reference}
                    </span>
                    {live === "romans" ? (
                      <OnScreen />
                    ) : (
                      <span
                        className={`relative inline-flex h-7 items-center rounded-[6px] px-3 t-sm font-medium text-white transition-transform ${
                          pressed
                            ? "scale-95 bg-[var(--accent-hover)]"
                            : "bg-[var(--accent)]"
                        }`}
                      >
                        Send
                        {t >= M && (
                          <svg
                            viewBox="0 0 16 16"
                            className="pointer-events-none absolute top-1/2 left-1/2 size-4"
                            style={{
                              transform: `translate(${(1 - cursor) * 100}px, ${(1 - cursor) * 60}px)`,
                              opacity: cursor > 0.02 ? 1 : 0,
                            }}
                          >
                            <path
                              d="M2 1.5 L2 13 L5.2 10.2 L7.4 14.6 L9.4 13.6 L7.2 9.4 L11.6 9.2 Z"
                              fill="#FFFFFF"
                              stroke="#081030"
                              strokeWidth="1"
                              strokeLinejoin="round"
                            />
                          </svg>
                        )}
                      </span>
                    )}
                  </div>
                  <p className="mt-1.5 line-clamp-2 t-sm leading-[1.5] text-[var(--dark-text-muted)]">
                    {SLIDES.romans.text}
                  </p>
                </div>
              ) : johnHeard ? (
                <div className="animate-[demo-card-in_.3s_cubic-bezier(.22,1,.36,1)]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="t-sm font-semibold text-white">
                      {SLIDES.john.reference}
                    </span>
                    {live === "john" ? (
                      <OnScreen />
                    ) : (
                      <span className="t-sm font-medium tabular-nums text-[var(--accent-on-dark)]">
                        Sending in {countdown}s
                      </span>
                    )}
                  </div>
                  <p className="mt-1.5 line-clamp-2 t-sm leading-[1.5] text-[var(--dark-text-muted)]">
                    {SLIDES.john.text}
                  </p>
                </div>
              ) : (
                <p className="text-center t-sm text-[var(--dark-text-muted)]">
                  Listening for Scripture…
                </p>
              )}
            </div>
          </div>
        </div>
      </div>
    </figure>
  );
}

function Waveform({
  level,
  t,
}: {
  level: number;
  t: number;
}): React.ReactElement {
  return (
    <span className="flex h-3.5 items-center gap-[3px]">
      {Array.from({ length: 7 }, (_, i) => {
        const h = 0.18 + level * 0.82 * Math.abs(Math.sin(t / 110 + i * 1.5));
        return (
          <i
            key={i}
            className="w-[2px] rounded-full bg-[var(--accent-on-dark)] transition-[height] duration-75"
            style={{ height: `${Math.round(h * 100)}%` }}
          />
        );
      })}
    </span>
  );
}

function Slide({
  shown,
  children,
}: {
  shown: boolean;
  children: React.ReactNode;
}): React.ReactElement {
  return (
    <div
      className={`absolute inset-0 flex flex-col items-center justify-center px-[8%] text-center transition-opacity duration-300 ease-out ${
        shown ? "opacity-100" : "opacity-0"
      }`}
    >
      {children}
    </div>
  );
}

function OnScreen(): React.ReactElement {
  return (
    <span className="t-sm font-medium text-[var(--accent-on-dark)]">
      On screen
    </span>
  );
}
