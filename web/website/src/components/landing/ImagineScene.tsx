"use client";

import { useEffect, useRef, useState } from "react";
import Image from "next/image";

const PROMPTS = [
  { text: "An empty sanctuary before dawn, light falling through dust", image: "/images/imagine-worship-bg.jpg" },
  { text: "The sea at first light, one break in the clouds", image: "/images/imagine-sermon-graphic.jpg" },
  { text: "Morning sun across a plain plaster wall", image: "/images/imagine-slide-deck.jpg" },
];

/** A sentence becomes the whole wall. */
export function ImagineScene(): React.ReactElement {
  const [pick, setPick] = useState(0);
  const [typed, setTyped] = useState(0);
  const [arrived, setArrived] = useState(false);
  const section = useRef<HTMLElement>(null);

  useEffect(() => {
    const el = section.current;
    if (!el) return;
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        seen.disconnect();
        if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) setTyped(PROMPTS[0].text.length);
        setArrived(true);
      },
      { rootMargin: "0px 0px -45% 0px" },
    );
    seen.observe(el);
    return () => seen.disconnect();
  }, []);

  useEffect(() => {
    if (!arrived || typed >= PROMPTS[pick].text.length) return;
    const id = window.setTimeout(() => setTyped((n) => n + 1), 22);
    return () => window.clearTimeout(id);
  }, [arrived, typed, pick]);

  const choose = (i: number): void => {
    setPick(i);
    setTyped(window.matchMedia("(prefers-reduced-motion: reduce)").matches ? PROMPTS[i].text.length : 0);
  };
  const done = typed >= PROMPTS[pick].text.length;

  return (
    <section ref={section} className="imagine landing-dark" aria-labelledby="imagine-title">
      <div className="feature-inner">
        <header className="feature-head">
          <h2 id="imagine-title">Kairo Imagine</h2>
          <p>
            Describe a background and AI makes it, ready to sit behind your
            lyrics. It makes sermon artwork and whole slide decks too. You
            connect your own OpenAI key.
          </p>
        </header>
        <div className="imagine-ask">
          <p className="imagine-prompt" aria-live="polite">
            <span aria-hidden="true">{PROMPTS[pick].text.slice(0, typed)}</span>
            <span className="sr-only">{PROMPTS[pick].text}</span>
            <i aria-hidden="true" data-typing={!done} />
          </p>
          <div role="group" aria-label="Try another description">
            {PROMPTS.map((p, i) => (
              <button key={p.image} type="button" aria-pressed={pick === i} aria-label={p.text} onClick={() => choose(i)}>
                <Image src={p.image} alt="" fill sizes="120px" />
              </button>
            ))}
          </div>
        </div>
        <div className="imagine-result">
          {PROMPTS.map((p, i) => (
            <Image key={p.image} src={p.image} alt="" fill sizes="90vw" className={i === pick && done ? "is-on" : ""} />
          ))}
          <p data-on={done}>
            Great is thy faithfulness,
            <br />
            morning by morning
          </p>
        </div>
      </div>
    </section>
  );
}
