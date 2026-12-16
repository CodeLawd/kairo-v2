"use client";

import { useState } from "react";
import { usePinnedStages } from "@/components/landing/usePinnedStages";

const STEPS = [
  {
    title: "Scan to join",
    body: "Put the QR code on screen. People join in their phone’s browser, with no app and no account.",
  },
  {
    title: "Ask and upvote",
    body: "Questions arrive live, and votes show which ones the room wants answered.",
  },
  {
    title: "Moderate together",
    body: "Invite helpers by email to approve, tidy typos, and reply privately. Only the booth can send a question to screen.",
  },
  {
    title: "Run a live poll",
    body: "Ask the room a question and show the results as votes come in.",
  },
] as const;

const QUESTIONS = [
  {
    author: "Grace",
    age: "1m",
    text: "How do we pray when we don’t feel like it?",
    votes: 24,
  },
  {
    author: "Anonymous",
    age: "2m",
    text: "What does Romans 8:28 mean in hard seasons?",
    votes: 17,
  },
  {
    author: "Daniel",
    age: "4m",
    text: "Can we sing the closing song again next week?",
    votes: 6,
  },
];

const POLL = {
  title: "Which service do you usually attend?",
  voters: 128,
  options: [
    { text: "Morning service", share: 0.46 },
    { text: "Evening service", share: 0.31 },
    { text: "Midweek group", share: 0.23 },
  ],
};

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function EngageStory({
  children,
}: {
  children: React.ReactNode;
}): React.ReactElement {
  const {
    ref,
    active: pinnedActive,
    stageProgress,
    enhanced,
    travel,
    goTo,
  } = usePinnedStages(STEPS.length);
  const [manualActive, setManualActive] = useState(1);

  const active = enhanced ? pinnedActive : manualActive;
  const local = enhanced ? stageProgress : 0.85;
  const select = (i: number): void => {
    if (enhanced) goTo(i);
    else setManualActive(i);
  };

  const scanned = active > 0 || (enhanced && local > 0.78);
  const asked =
    active === 0
      ? 0
      : active > 1
        ? 3
        : Math.min(3, Math.max(1, Math.ceil(local * 3.2)));
  const voteP =
    active > 1
      ? 1
      : active === 1
        ? Math.min(1, Math.max(0.25, local * 1.25))
        : 0;
  const onScreen = active === 2 && (!enhanced || local > 0.22);
  const replied = active > 2 || (active === 2 && (!enhanced || local > 0.5));
  const pollP = active === 3 ? Math.min(1, Math.max(0.18, local * 1.35)) : 0;

  return (
    <section
      ref={ref}
      id="engage"
      aria-labelledby="engage-title"
      className="relative bg-[var(--surface)] text-[var(--text)]"
      style={enhanced ? { minHeight: travel } : undefined}
    >
      <div
        className={
          enhanced
            ? "sticky top-0 flex min-h-screen items-center pt-20 pb-6"
            : "py-[clamp(72px,9vw,120px)]"
        }
      >
        <div className={container}>
          <div className="mx-auto max-w-[680px] text-center">
            {children}

            <ol
              className="mt-7 flex flex-wrap items-center justify-center gap-x-6 gap-y-2 border-b border-[var(--line)] t-sm"
              aria-label="Engage workflow steps"
            >
              {STEPS.map(({ title }, i) => {
                const on = i === active;
                return (
                  <li key={title}>
                    <button
                      type="button"
                      onClick={() => select(i)}
                      aria-current={on ? "step" : undefined}
                      className={`landing-press relative min-h-11 pb-3 font-medium transition-colors duration-200 ${
                        on
                          ? "text-[var(--text)]"
                          : "text-[var(--text-muted)] hover:text-[var(--text)]"
                      }`}
                    >
                      {title}
                      <span
                        aria-hidden="true"
                        className={`absolute inset-x-0 bottom-0 h-[2px] bg-[var(--accent)] transition-opacity duration-200 ${
                          on ? "opacity-100" : "opacity-0"
                        }`}
                      />
                    </button>
                  </li>
                );
              })}
            </ol>

            <p className="mx-auto mt-4 min-h-[3.2em] max-w-[54ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              {STEPS[active].body}
            </p>
          </div>

          <div
            className={`mx-auto mt-6 rounded-[var(--radius-stage)] bg-white p-5 sm:p-8 ${
              enhanced ? "max-w-[clamp(760px,calc((100svh-400px)*1.8),1200px)] !p-6" : ""
            }`}
            aria-hidden="true"
          >
            <div className="flex flex-col gap-8 sm:flex-row sm:items-end sm:gap-8 min-[1201px]:gap-12">
              {/* Sanctuary screen */}
              <div className="min-w-0 flex-1">
                <div className="landing-view relative aspect-video w-full overflow-hidden rounded-[var(--radius-panel)] bg-[var(--dark-bg)] ring-1 ring-[var(--dark-line)]">
                  <div
                    className="absolute inset-0 bg-cover bg-center"
                    style={{
                      backgroundImage: "url('/images/room-choir.jpg')",
                    }}
                  />
                  <div className="absolute inset-0 bg-[#081030]/60" />

                  <ScreenLayer show={active === 0}>
                    <div className="flex w-[86%] items-center justify-center gap-[6cqw] rounded-[2cqw] bg-[#0F1A42] px-[5cqw] py-[4cqw] text-white ring-1 ring-white/12">
                      <div className="w-[20cqw] shrink-0 rounded-[1.2cqw] bg-white p-[1cqw]">
                        <FakeQr />
                      </div>
                      <div className="min-w-0 text-left">
                        <p className="text-[2.2cqw] font-medium text-[#DCE6FF]">
                          Scan to ask a question
                        </p>
                        <p className="mt-[0.5cqw] text-[6.2cqw] leading-none font-semibold tracking-[0.5cqw] tabular-nums text-white">
                          K7Q4MP
                        </p>
                        <p className="mt-[1.1cqw] text-[1.9cqw] text-[var(--dark-text-muted)]">
                          kairopresenter.com/q/K7Q4MP
                        </p>
                      </div>
                    </div>
                  </ScreenLayer>

                  <ScreenLayer show={active === 1 || active === 2}>
                    {onScreen ? (
                      <div className="w-[86%] animate-[engage-in_.35s_ease-out] rounded-[2cqw] bg-[#0F1A42] px-[5cqw] py-[3.8cqw] text-left text-white ring-1 ring-white/12">
                        <p className="text-[2cqw] font-medium text-[#DCE6FF]">
                          {QUESTIONS[0].author}
                        </p>
                        <p className="mt-[1.2cqw] text-[4cqw] leading-[1.3] font-medium tracking-tight text-white">
                          {QUESTIONS[0].text}
                        </p>
                      </div>
                    ) : (
                      <div className="rounded-[var(--radius-panel)] bg-[#0F1A42] px-[4cqw] py-[2.5cqw] text-center text-white ring-1 ring-white/12">
                        <p className="text-[2.2cqw] font-medium text-white">
                          Ask us anything
                        </p>
                        <p className="mt-[0.6cqw] text-[1.8cqw] text-[var(--dark-text-muted)]">
                          kairopresenter.com/q/K7Q4MP
                        </p>
                      </div>
                    )}
                  </ScreenLayer>

                  <ScreenLayer show={active === 3}>
                    <div className="w-[86%] rounded-[2cqw] bg-[#0F1A42] p-[4cqw] text-left text-white ring-1 ring-white/12">
                      <div className="flex items-center justify-between">
                        <span className="text-[2cqw] font-medium text-[var(--accent-on-dark)]">
                          Live poll
                        </span>
                        <span className="text-[1.9cqw] tabular-nums text-[var(--dark-text-muted)]">
                          {Math.round(POLL.voters * pollP)} votes
                        </span>
                      </div>
                      <p className="mt-[0.8cqw] text-[3.5cqw] leading-tight font-semibold text-white">
                        {POLL.title}
                      </p>
                      <div className="mt-[2.2cqw] space-y-[1.6cqw]">
                        {POLL.options.map((o) => {
                          const pct = Math.round(o.share * 100);
                          return (
                            <div key={o.text}>
                              <div className="flex justify-between text-[2.2cqw] font-medium text-white">
                                <span>{o.text}</span>
                                <span className="tabular-nums text-white">
                                  {pct}%
                                </span>
                              </div>
                              <div className="mt-[0.7cqw] h-[1.2cqw] overflow-hidden rounded-full bg-white/15">
                                <div
                                  className="h-full w-full origin-left rounded-full bg-[var(--accent)] transition-transform duration-150 ease-out"
                                  style={{
                                    transform: `scaleX(${(o.share * pollP).toFixed(3)})`,
                                  }}
                                />
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  </ScreenLayer>
                </div>

                <div className="mt-3.5 flex h-6 items-center justify-between t-sm text-[var(--text-muted)]">
                  <span>On screen</span>
                  <span
                    className={`font-medium text-[var(--text)] transition-opacity duration-200 ${
                      onScreen ? "opacity-100" : "opacity-0"
                    }`}
                  >
                    {replied
                      ? "Moderator replied to Grace"
                      : "Approved by moderator"}
                  </span>
                </div>
              </div>

              {/* Audience phone */}
              <div className="w-full max-w-[252px] shrink-0 self-center sm:w-[31%] sm:self-end min-[1201px]:w-[244px]">
                <div className="rounded-[28px] bg-[#081030] p-[6px] ring-1 ring-[var(--line)]">
                  <div className="landing-view relative aspect-[9/18.5] w-full overflow-hidden rounded-[22px] bg-[#F4F6FA] text-[#081030]">
                    <div className="absolute top-[2cqw] left-1/2 z-20 h-[3.8cqw] w-[26cqw] -translate-x-1/2 rounded-full bg-[#081030]" />

                    <div
                      className={`absolute inset-0 z-10 flex flex-col justify-between bg-[#081030] p-[5cqw] transition-[opacity,transform] duration-300 ease-out ${
                        scanned
                          ? "pointer-events-none scale-105 opacity-0"
                          : "scale-100 opacity-100"
                      }`}
                    >
                      <div className="pt-[6cqw] text-center">
                        <p className="text-[3.8cqw] font-medium text-white">
                          Camera
                        </p>
                      </div>
                      <div className="relative mx-auto aspect-square w-[72%]">
                        <div className="absolute inset-0 rounded-[4cqw] border-2 border-[var(--accent-on-dark)]" />
                        <div className="flex h-full items-center justify-center p-[4cqw]">
                          <div className="w-[85%] rounded-[2cqw] bg-white p-[2cqw]">
                            <FakeQr />
                          </div>
                        </div>
                        <div
                          className={`absolute -bottom-[8cqw] left-1/2 -translate-x-1/2 whitespace-nowrap rounded-full bg-[var(--accent)] px-[3.5cqw] py-[1.4cqw] text-[3.4cqw] font-semibold text-white transition-[opacity,transform] duration-250 ${
                            local > 0.25
                              ? "scale-100 opacity-100"
                              : "scale-95 opacity-0"
                          }`}
                        >
                          kairopresenter.com/q/K7Q4MP →
                        </div>
                      </div>
                      <div className="pb-[6cqw] text-center">
                        <p className="text-[3.4cqw] text-[var(--dark-text-muted)]">
                          Scanning screen QR code…
                        </p>
                      </div>
                    </div>

                    <div className="bg-[var(--accent)] px-[4cqw] pt-[8cqw] pb-[3.5cqw] text-white">
                      <div className="flex items-center justify-between text-[3.2cqw] font-medium text-[#DCE6FF]">
                        <span>Grace Church</span>
                        <span className="tabular-nums">#K7Q4MP</span>
                      </div>
                      <p className="mt-[0.6cqw] text-[4.6cqw] leading-tight font-semibold text-white">
                        Sunday Q&amp;A
                      </p>
                      <div className="mt-[3cqw] flex gap-[1cqw] rounded-[2.5cqw] bg-[#081030]/25 p-[0.8cqw]">
                        <span
                          className={`flex-1 rounded-[2cqw] py-[1.2cqw] text-center text-[3.6cqw] font-semibold transition-colors ${
                            active !== 3
                              ? "bg-white/25 text-white"
                              : "text-[#DCE6FF]"
                          }`}
                        >
                          Q&amp;A
                        </span>
                        <span
                          className={`flex-1 rounded-[2cqw] py-[1.2cqw] text-center text-[3.6cqw] font-semibold transition-colors ${
                            active === 3
                              ? "bg-white/25 text-white"
                              : "text-[#DCE6FF]"
                          }`}
                        >
                          Polls
                        </span>
                      </div>
                    </div>

                    {active !== 3 ? (
                      <div className="space-y-[3cqw] p-[3.5cqw]">
                        <div className="flex items-center gap-[2.5cqw] rounded-[3cqw] border border-[#DCE2EC] bg-white px-[3.5cqw] py-[2.8cqw]">
                          <span className="size-[6.5cqw] shrink-0 rounded-full bg-[#E8ECF4]" />
                          <span className="text-[3.6cqw] text-[#4A5366]">
                            Ask a question…
                          </span>
                        </div>
                        <div className="space-y-[2.2cqw]">
                          {asked === 0 ? (
                            <div className="rounded-[3cqw] border border-[#DCE2EC] bg-white p-[4cqw] text-center">
                              <p className="text-[3.8cqw] font-semibold text-[#081030]">
                                Connected to Sunday Q&amp;A
                              </p>
                              <p className="mt-[1.2cqw] text-[3.2cqw] leading-[1.4] text-[#4A5366]">
                                Send a question anytime. The room can upvote
                                what they want answered most.
                              </p>
                            </div>
                          ) : (
                            QUESTIONS.slice(0, asked).map((q, i) => (
                              <div
                                key={q.text}
                                className="animate-[engage-in_.3s_ease-out] rounded-[3cqw] border border-[#DCE2EC] bg-white p-[3.2cqw]"
                              >
                                <div className="flex items-center justify-between">
                                  <div>
                                    <p className="text-[3.4cqw] font-semibold text-[#081030]">
                                      {q.author}
                                    </p>
                                    <p className="text-[2.6cqw] text-[#4A5366]">
                                      {q.age} ago
                                    </p>
                                  </div>
                                  <span
                                    className={`flex items-center gap-1 rounded-full px-[2.4cqw] py-[0.8cqw] text-[3.2cqw] font-semibold tabular-nums transition-colors ${
                                      i === 0 && voteP > 0.4
                                        ? "bg-[var(--accent)] text-white"
                                        : "bg-[#E8ECF4] text-[#081030]"
                                    }`}
                                  >
                                    ▲ {Math.round(q.votes * voteP)}
                                  </span>
                                </div>
                                <p className="mt-[2cqw] text-[3.6cqw] leading-[1.35] text-[#081030]">
                                  {q.text}
                                </p>
                                {i === 0 && replied ? (
                                  <div className="mt-[2.2cqw] rounded-[2cqw] bg-[#F4F6FA] p-[2.2cqw] text-[3.2cqw] leading-[1.35]">
                                    <p className="font-semibold text-[var(--accent)]">
                                      Answered by the team
                                    </p>
                                    <p className="mt-[0.5cqw] text-[#081030]">
                                      Pastor will cover this in the sermon.
                                    </p>
                                  </div>
                                ) : null}
                              </div>
                            ))
                          )}
                        </div>
                      </div>
                    ) : (
                      <div className="space-y-[2.8cqw] p-[3.5cqw]">
                        <div className="rounded-[3cqw] border border-[#DCE2EC] bg-white p-[3.5cqw]">
                          <span className="text-[3cqw] font-semibold text-[var(--accent)]">
                            Live poll
                          </span>
                          <p className="mt-[0.8cqw] text-[4cqw] leading-tight font-semibold text-[#081030]">
                            {POLL.title}
                          </p>
                          <div className="mt-[3cqw] space-y-[1.8cqw]">
                            {POLL.options.map((o, idx) => {
                              const isSelected = idx === 0 && local > 0.15;
                              return (
                                <div
                                  key={o.text}
                                  className={`flex items-center justify-between rounded-[2.5cqw] border p-[2.6cqw] text-[3.4cqw] transition-colors ${
                                    isSelected
                                      ? "border-[var(--accent)] bg-[#EEF3FF] font-semibold text-[#081030]"
                                      : "border-[#DCE2EC] bg-white text-[#081030]"
                                  }`}
                                >
                                  <span>{o.text}</span>
                                  {isSelected && (
                                    <span className="text-[3cqw] text-[var(--accent)]">
                                      ✓
                                    </span>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        </div>
                        <div className="flex items-center justify-between rounded-[3cqw] border border-[#DCE2EC] bg-white px-[3.5cqw] py-[2.8cqw] text-[3.2cqw]">
                          <span className="font-medium text-[#081030]">
                            Vote recorded
                          </span>
                          <span className="tabular-nums text-[#4A5366]">
                            {Math.round(POLL.voters * pollP)} live
                          </span>
                        </div>
                      </div>
                    )}
                  </div>
                </div>

                <p className="mt-3.5 text-center t-sm text-[var(--text-muted)] sm:text-left">
                  In a phone browser
                </p>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function ScreenLayer({
  show,
  children,
}: {
  show: boolean;
  children: React.ReactNode;
}): React.ReactElement {
  return (
    <div
      className={`absolute inset-0 grid place-items-center p-[4cqw] transition-[opacity,transform] duration-300 ease-[var(--ease-out)] motion-reduce:transition-none ${
        show
          ? "scale-100 opacity-100"
          : "pointer-events-none scale-[0.99] opacity-0"
      }`}
    >
      {children}
    </div>
  );
}

function FakeQr(): React.ReactElement {
  const n = 21;
  const finder = (x: number, y: number): boolean => {
    for (const [fx, fy] of [
      [0, 0],
      [n - 7, 0],
      [0, n - 7],
    ])
      if (x >= fx && x < fx + 7 && y >= fy && y < fy + 7) return true;
    return false;
  };
  const cells: React.ReactElement[] = [];
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++)
      if (!finder(x, y) && (x * 31 + y * 17 + x * y) % 7 < 3)
        cells.push(<rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" />);
  const Finder = ({ x, y }: { x: number; y: number }): React.ReactElement => (
    <g>
      <rect x={x} y={y} width="7" height="7" />
      <rect x={x + 1} y={y + 1} width="5" height="5" fill="#fff" />
      <rect x={x + 2} y={y + 2} width="3" height="3" />
    </g>
  );
  return (
    <svg
      viewBox={`0 0 ${n} ${n}`}
      className="block h-auto w-full"
      fill="#081030"
      shapeRendering="crispEdges"
    >
      {cells}
      <Finder x={0} y={0} />
      <Finder x={n - 7} y={0} />
      <Finder x={0} y={n - 7} />
    </svg>
  );
}
