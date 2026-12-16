"use client";

import { useState } from "react";
import Image from "next/image";
import { usePinnedStages } from "@/components/landing/usePinnedStages";

const VIEWS = [
  {
    title: "The room",
    body: "Lyrics, Scripture, slides and video on projectors, TVs and LED walls.",
  },
  {
    title: "The stage",
    body: "Current and next line, the clock, countdowns, notes and a prompter.",
  },
  {
    title: "The lobby",
    body: "Its own playlist of images and video, whatever the room is seeing.",
  },
  {
    title: "The stream",
    body: "Lower thirds over NDI, Blackmagic DeckLink or Syphon. Up to four NDI feeds.",
  },
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function ScreenViews({
  children,
}: {
  children: React.ReactNode;
}): React.ReactElement {
  const {
    ref,
    active: pinnedActive,
    enhanced,
    travel,
    goTo,
  } = usePinnedStages(VIEWS.length);
  const [manualActive, setManualActive] = useState(0);

  const active = enhanced ? pinnedActive : manualActive;
  const select = (i: number): void => {
    if (enhanced) goTo(i);
    else setManualActive(i);
  };

  const frame = (index: number, bgClass = "bg-[var(--dark-bg)]"): string =>
    `landing-view relative cursor-pointer overflow-hidden rounded-[var(--radius-panel)] ${bgClass} text-left transition-[opacity,transform,outline-color] duration-300 ease-[var(--ease-out)] motion-reduce:transition-none ${
      active === index
        ? "scale-100 ring-[3px] ring-[var(--accent)] ring-offset-4 ring-offset-[var(--surface)]"
        : "scale-[0.985]"
    }`;

  return (
    <section
      ref={ref}
      id="screens"
      aria-labelledby="screens-title"
      className="relative bg-[var(--surface)] text-[var(--text)]"
      style={enhanced ? { minHeight: travel } : undefined}
    >
      <div
        className={
          enhanced
            ? "sticky top-0 flex min-h-screen items-center py-20"
            : "py-[clamp(72px,9vw,120px)]"
        }
      >
        <div
          className={`${container} grid items-center gap-12 min-[1024px]:grid-cols-[minmax(0,0.84fr)_minmax(0,1.16fr)] min-[1024px]:gap-16`}
        >
          <div>
            {children}
            <p className="mt-4 max-w-[46ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              One click changes all of them, and each screen shows it in the look
              you chose for it.
            </p>
            <ul className="mt-8 space-y-2">
              {VIEWS.map(({ title, body }, i) => {
                const on = active === i;
                return (
                  <li key={title}>
                    <button
                      type="button"
                      className={`landing-press w-full rounded-[var(--radius-control)] px-4 py-4 text-left transition-colors duration-200 ${
                        on
                          ? "bg-white text-[var(--text)]"
                          : "bg-transparent hover:bg-white/60"
                      }`}
                      onClick={() => select(i)}
                      aria-current={on ? "step" : undefined}
                    >
                      <span
                        className={`block t-body font-semibold tracking-[-0.01em] ${
                          on ? "text-[var(--text)]" : "text-[var(--text-muted)]"
                        }`}
                      >
                        {title}
                      </span>
                      <span
                        className={`mt-1 block t-sm leading-[1.5] ${
                          on ? "text-[var(--text-muted)]" : "text-[var(--text-muted)]"
                        }`}
                      >
                        {body}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>

          <div
            className="grid grid-cols-[2fr_1fr] gap-3 min-[701px]:gap-4"
            aria-label="Room, stage, lobby, and broadcast outputs running simultaneously"
          >
            <div className="grid gap-3 min-[701px]:gap-4">
              <button
                type="button"
                onClick={() => select(0)}
                className={`${frame(0)} aspect-video`}
                aria-label="Preview sanctuary screen"
              >
                <Image
                  src="/images/imagine-worship-bg.jpg"
                  alt=""
                  fill
                  sizes="(min-width: 1024px) 40vw, 70vw"
                  className="object-cover"
                />
                <div className="absolute inset-0 bg-black/30" aria-hidden="true" />
                <div className="absolute inset-0 grid place-items-center px-[8%] text-center text-[4.5cqw] leading-[1.28] font-medium tracking-[-0.02em] text-white">
                  <p>
                    Amazing grace, how sweet the sound
                    <br />
                    That saved a wretch like me
                  </p>
                </div>
              </button>

              <div className="grid grid-cols-2 gap-3 min-[701px]:gap-4">
                <button
                  type="button"
                  onClick={() => select(1)}
                  className={`${frame(1)} aspect-video bg-[#081030] text-white`}
                  aria-label="Preview stage confidence screen"
                >
                  <div className="absolute inset-0 flex flex-col justify-between p-[6cqw]">
                    <div className="flex justify-between text-[6cqw] font-medium tabular-nums">
                      <span>10:42</span>
                      <span className="text-[var(--accent-on-dark)]">04:59</span>
                    </div>
                    <div>
                      <p className="text-[7.2cqw] leading-[1.15] font-medium tracking-[-0.02em] text-white">
                        Amazing grace, how sweet the sound
                      </p>
                      <p className="mt-[2.5cqw] text-[5.6cqw] leading-[1.2] text-[var(--dark-text-muted)]">
                        That saved a wretch like me
                      </p>
                    </div>
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() => select(3)}
                  className={`${frame(3)} aspect-video`}
                  aria-label="Preview broadcast NDI and SDI output"
                >
                  <Image
                    src="/images/room-reader.jpg"
                    alt=""
                    fill
                    sizes="(min-width: 1024px) 20vw, 35vw"
                    className="object-cover object-[50%_20%]"
                  />
                  <span className="absolute top-[4cqw] right-[4cqw] rounded-[1.4cqw] bg-[#081030]/90 px-[2.4cqw] py-[0.8cqw] text-[4.2cqw] font-medium text-white">
                    NDI / SDI
                  </span>
                  <div className="absolute inset-x-[4.5cqw] bottom-[4.5cqw] rounded-[1.8cqw] bg-[#081030]/92 px-[4cqw] py-[2.4cqw] text-white">
                    <p className="text-[6cqw] leading-tight font-medium">
                      Amazing grace
                    </p>
                    <p className="mt-[0.6cqw] text-[4.6cqw] leading-tight text-[var(--dark-text-muted)]">
                      How sweet the sound
                    </p>
                  </div>
                </button>
              </div>
            </div>

            <button
              type="button"
              onClick={() => select(2)}
              className={`${frame(2, "bg-[#1446D4]")} text-white`}
              aria-label="Preview lobby display"
            >
              <div className="absolute inset-0 flex flex-col justify-end p-[9cqw]">
                <p className="text-[6cqw] font-medium text-[#DCE6FF]">Lobby</p>
                <p className="mt-[2.5cqw] text-[14cqw] leading-[1.04] font-medium tracking-[-0.03em] text-white">
                  Welcome home.
                </p>
                <p className="mt-[4.5cqw] text-[6.8cqw] leading-[1.35] text-[#DCE6FF]">
                  Coffee in the foyer right after service.
                </p>
              </div>
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}
