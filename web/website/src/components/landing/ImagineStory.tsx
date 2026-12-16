"use client";

import { useState } from "react";
import Image from "next/image";
import { usePinnedStages } from "@/components/landing/usePinnedStages";

const SCENES = [
  {
    tab: "Motion backgrounds",
    prompt: "Calm sanctuary light rays, cool slate architecture, 16:9",
    body: "Make a still, then set it gently moving with zoom, drift, light rays, haze or depth. No video files.",
    caption: "16:9 motion background, ready for lyrics",
  },
  {
    tab: "Sermon graphics",
    prompt: "Dawn breaking over a dark ocean horizon, sermon series artwork",
    body: "Make series artwork and announcements, then refine them in Kairo.",
    caption: "Series artwork, editable in Kairo",
  },
  {
    tab: "Slide decks",
    prompt: "Turn Sunday’s Romans 8 outline into a four-slide presentation deck",
    body: "Turn an outline into a deck, then adjust each slide before the service.",
    caption: "Four-slide deck, live in Kairo",
  },
] as const;

const DECK_SLIDES = [
  {
    label: "Opening",
    subtitle: "Romans 8 series",
    title: "More Than Conquerors",
    body: "Finding steady hope when life does not go to plan.",
    align: "left" as const,
  },
  {
    label: "Scripture",
    subtitle: "Romans 8:28 (KJV)",
    title: "All things work together for good",
    body: "To them that love God, to them who are the called according to his purpose.",
    align: "center" as const,
  },
  {
    label: "Point one",
    subtitle: "Main idea",
    title: "Hope holds when plans change",
    body: "Faithfulness is not tied to predictability.",
    align: "left" as const,
  },
  {
    label: "Response",
    subtitle: "Closing prayer",
    title: "Nothing can separate us",
    body: "Romans 8:38 to 39, benediction and worship response",
    align: "center" as const,
  },
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function ImagineStory(): React.ReactElement {
  const {
    ref,
    active: pinnedActive,
    stageProgress,
    enhanced,
    travel,
    goTo,
  } = usePinnedStages(SCENES.length);
  const [manualActive, setManualActive] = useState(0);
  const [selectedSlide, setSelectedSlide] = useState<number | null>(null);

  const active = enhanced ? pinnedActive : manualActive;
  const select = (i: number): void => {
    if (enhanced) goTo(i);
    else setManualActive(i);
  };

  const deckSlideIdx =
    selectedSlide !== null
      ? selectedSlide
      : active === 2 && enhanced
        ? Math.min(3, Math.floor(stageProgress * 4))
        : 1;
  const currentSlide = DECK_SLIDES[deckSlideIdx];

  return (
    <section
      ref={ref}
      id="imagine"
      aria-labelledby="imagine-title"
      className="relative bg-[var(--bg)] text-[var(--text)]"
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
          className={`${container} grid items-center gap-12 min-[1024px]:grid-cols-[minmax(0,0.82fr)_minmax(0,1.18fr)] min-[1024px]:gap-16`}
        >
          {/* Left column: copy + clean tab switcher */}
          <div>
            <h2
              className="t-heading font-semibold text-[var(--text)] text-balance"
              id="imagine-title"
            >
              Describe the visual. Imagine makes it.
            </h2>

            <p className="mt-5 max-w-[46ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              Make worship backgrounds, sermon artwork and slide decks from a
              sentence, inside the app. Motion loops are built in and free.
            </p>

            <ol
              className="mt-9 flex flex-wrap gap-x-6 gap-y-2 border-b border-[var(--line)] t-sm"
              aria-label="Kairo Imagine examples"
            >
              {SCENES.map(({ tab }, i) => {
                const on = active === i;
                return (
                  <li key={tab}>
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
                      {tab}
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

            <p className="mt-5 min-h-[3.2em] max-w-[46ch] t-body leading-[1.55] text-[var(--text)]">
              {SCENES[active].body}
            </p>

            <p className="mt-5 t-sm leading-[1.5] text-[var(--text-muted)]">
              Connect your OpenAI key once on your Kairo account so Imagine is
              ready on every booth computer you sign in to.
            </p>
          </div>

          {/* Right column: Studio preview monitor */}
          <div className="overflow-hidden rounded-[var(--radius-stage)] border border-[var(--dark-line)] bg-[var(--dark-surface)] text-[var(--dark-text)]">
            <div className="border-b border-[var(--dark-line)] bg-[var(--dark-bg)] px-5 py-4">
              <div className="flex flex-wrap items-center justify-between gap-2 t-sm text-[var(--dark-text-muted)]">
                <span className="font-medium text-[var(--dark-text)]">
                  Kairo Imagine
                </span>
                <span>{SCENES[active].caption}</span>
              </div>
              <div className="mt-3 rounded-[var(--radius-control)] border border-[var(--dark-line)] bg-[var(--dark-surface)] px-4 py-2.5 t-sm text-[var(--dark-text)]">
                <span className="block truncate">{SCENES[active].prompt}</span>
              </div>
            </div>

            <div className="p-5">
              <div className="landing-view relative aspect-[16/10.5] w-full overflow-hidden rounded-[var(--radius-panel)] bg-[var(--dark-bg)] ring-1 ring-[var(--dark-line)]">
                {/* Artifact 0: Motion Worship Background */}
                <ArtifactLayer show={active === 0}>
                  <Image
                    src="/images/imagine-worship-bg.jpg"
                    alt="Generated sanctuary worship background with subtle light rays"
                    fill
                    sizes="(min-width: 1024px) 48vw, 92vw"
                    className="object-cover"
                  />
                  <div className="absolute inset-0 bg-black/25" />
                  <div className="absolute inset-0 flex flex-col items-center justify-center px-[10%] text-center">
                    <p className="text-[4.6cqw] leading-[1.26] font-medium tracking-[-0.02em] text-white">
                      Be Thou my vision,
                      <br />
                      O Lord of my heart
                    </p>
                  </div>
                </ArtifactLayer>

                {/* Artifact 1: Sermon Series Artwork */}
                <ArtifactLayer show={active === 1}>
                  <Image
                    src="/images/imagine-sermon-graphic.jpg"
                    alt="Generated sermon series graphic over ocean dawn"
                    fill
                    sizes="(min-width: 1024px) 48vw, 92vw"
                    className="object-cover"
                  />
                  <div className="absolute inset-0 bg-black/30" />
                  <div className="absolute inset-0 flex flex-col justify-between p-[7cqw] text-left">
                    <span className="text-[2.4cqw] font-medium text-[#DCE6FF]">
                      Sunday series in John 3
                    </span>
                    <div>
                      <p className="max-w-[12ch] text-[7.2cqw] leading-[1.04] font-medium tracking-[-0.03em] text-white">
                        The Heart of the Gospel.
                      </p>
                      <p className="mt-[2.2cqw] text-[2.4cqw] text-[#DCE6FF]">
                        Grace Community, 9:00 AM and 11:00 AM
                      </p>
                    </div>
                  </div>
                </ArtifactLayer>

                {/* Artifact 2: Multi-Slide Presentation Deck */}
                <ArtifactLayer show={active === 2}>
                  <div className="flex h-full flex-col justify-between bg-[#081030] p-[3.2cqw]">
                    <div className="relative flex-1 overflow-hidden rounded-[1.4cqw] ring-1 ring-white/15">
                      <Image
                        src="/images/imagine-slide-deck.jpg"
                        alt="Generated sermon presentation slide canvas"
                        fill
                        sizes="(min-width: 1024px) 44vw, 88vw"
                        className="object-cover"
                      />
                      <div className="absolute inset-0 bg-black/40" />

                      <div
                        className={`relative z-1 flex h-full flex-col justify-center px-[7cqw] py-[5cqw] ${
                          currentSlide.align === "center"
                            ? "items-center text-center"
                            : "items-start text-left"
                        }`}
                      >
                        <span className="text-[2.2cqw] font-medium text-[#DCE6FF]">
                          {currentSlide.subtitle}
                        </span>
                        <p className="mt-[1.4cqw] max-w-[18ch] text-[4.8cqw] leading-[1.1] font-medium tracking-[-0.025em] text-white">
                          {currentSlide.title}
                        </p>
                        <p className="mt-[1.6cqw] max-w-[38ch] text-[2.3cqw] leading-[1.45] text-[#DCE6FF]">
                          {currentSlide.body}
                        </p>
                      </div>
                    </div>

                    <div className="mt-[2.4cqw] grid grid-cols-4 gap-[2cqw]">
                      {DECK_SLIDES.map((slide, idx) => {
                        const isCurrent = deckSlideIdx === idx;
                        return (
                          <button
                            key={slide.label}
                            type="button"
                            onClick={() => setSelectedSlide(idx)}
                            className={`landing-press relative aspect-video overflow-hidden rounded-[1cqw] bg-[#0F1A42] text-left transition-[opacity,transform] duration-200 ${
                              isCurrent
                                ? "opacity-100 ring-2 ring-[var(--accent-on-dark)]"
                                : "opacity-60 ring-1 ring-white/15 hover:opacity-90"
                            }`}
                          >
                            <Image
                              src="/images/imagine-slide-deck.jpg"
                              alt=""
                              fill
                              sizes="120px"
                              className="object-cover opacity-40"
                            />
                            <div className="relative z-1 flex h-full flex-col justify-between p-[1.4cqw]">
                              <span className="text-[1.4cqw] font-medium text-[#DCE6FF]">
                                {slide.label}
                              </span>
                              <p className="line-clamp-2 text-[1.65cqw] leading-[1.15] font-medium text-white">
                                {slide.title}
                              </p>
                            </div>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </ArtifactLayer>
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}

function ArtifactLayer({
  show,
  children,
}: {
  show: boolean;
  children: React.ReactNode;
}): React.ReactElement {
  return (
    <div
      className={`absolute inset-0 transition-[opacity,transform] duration-300 ease-[var(--ease-out)] motion-reduce:transition-none ${
        show
          ? "scale-100 opacity-100"
          : "pointer-events-none scale-[1.01] opacity-0"
      }`}
    >
      {children}
    </div>
  );
}
