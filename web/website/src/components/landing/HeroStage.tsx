"use client";

import { useState } from "react";
import Image from "next/image";

const MODES = [
  {
    id: "presentation",
    label: "Slides & lyrics",
    summary:
      "Run worship sets with bilingual lyrics, PowerPoint and PDF slide grids, live camera picture-in-picture, and websites behind text.",
    output: "Main sanctuary display, 60 fps native engine",
  },
  {
    id: "outputs",
    label: "Screens & SDI",
    summary:
      "Drive connected projectors, stage confidence monitors, independent lobby playlists, up to four NDI feeds, Blackmagic DeckLink SDI, and Syphon.",
    output: "Per-screen Looks and live media routing",
  },
  {
    id: "scripture",
    label: "Live Scripture",
    summary:
      "Listen straight off your sound desk or Dante channel. Spoken references and paraphrases stage automatically for one-click output.",
    output: "Offline KJV, BBE, BSB, and licensed Bibles",
  },
  {
    id: "studio",
    label: "Motion studio",
    summary:
      "Generate worship backgrounds, sermon series artwork, and slide decks inside Kairo, then set stills gently in motion without video files.",
    output: "Kairo Imagine and built-in colour loops",
  },
  {
    id: "control",
    label: "Hardware & Q&A",
    summary:
      "Control cues and screen looks from a Stream Deck via Bitfocus Companion, record 1080p60 ProRes or H.264 capture, and host live room Q&A.",
    output: "Bitfocus Companion, Capture, and Engage",
  },
] as const;

export function HeroStage(): React.ReactElement {
  const [selected, setSelected] = useState(0);
  const current = MODES[selected];

  return (
    <div className="mx-auto mt-12 w-full max-w-[1200px] sm:mt-16">
      <div className="overflow-hidden rounded-[var(--radius-stage)] border border-[var(--dark-line)] bg-[var(--dark-surface)]">
        {/* Authentic dual-monitor Kairo booth photograph */}
        <div className="relative aspect-[1672/941] w-full overflow-hidden bg-[var(--dark-bg)]">
          <Image
            src="/images/kairo-worship-hero.webp"
            alt="Production operator running Kairo Presenter across dual monitors during a live service"
            width={1672}
            height={941}
            priority
            sizes="(min-width: 1280px) 1200px, (min-width: 768px) 92vw, 96vw"
            className="h-full w-full object-cover object-center"
          />
        </div>

        {/* Connected capability switcher bar — shows the breadth of Kairo immediately */}
        <div className="border-t border-[var(--dark-line)] bg-[var(--dark-surface)] p-4 sm:p-6">
          <div
            role="tablist"
            aria-label="Kairo platform layers"
            className="flex flex-wrap gap-1 rounded-[var(--radius-control)] bg-[var(--dark-bg)] p-1"
          >
            {MODES.map((mode, i) => {
              const active = selected === i;
              return (
                <button
                  key={mode.id}
                  role="tab"
                  type="button"
                  id={`hero-tab-${mode.id}`}
                  aria-selected={active}
                  aria-controls={`hero-panel-${mode.id}`}
                  onClick={() => setSelected(i)}
                  className={`landing-press min-h-11 flex-1 basis-[130px] rounded-[6px] px-3 py-2 t-sm font-medium transition-colors duration-150 ${
                    active
                      ? "bg-[var(--dark-surface-raised)] text-[var(--dark-text)]"
                      : "text-[var(--dark-text-muted)] hover:text-[var(--dark-text)]"
                  }`}
                >
                  {mode.label}
                </button>
              );
            })}
          </div>

          <div
            role="tabpanel"
            id={`hero-panel-${current.id}`}
            aria-labelledby={`hero-tab-${current.id}`}
            className="mt-5 grid gap-3 text-left sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end sm:gap-8"
          >
            <p className="max-w-[62ch] t-body leading-[1.55] text-[var(--dark-text)] text-pretty">
              {current.summary}
            </p>
            <p className="t-sm font-medium text-[var(--accent-on-dark)] sm:text-right">
              {current.output}
            </p>
          </div>
        </div>
      </div>
    </div>
  );
}
