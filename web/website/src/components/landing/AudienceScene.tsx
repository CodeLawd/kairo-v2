"use client";

import { useEffect, useRef, useState } from "react";
import { ChevronUp } from "lucide-react";

const ASKED = [
  { text: "How do we pray when we don’t feel like it?", votes: 24 },
  { text: "Where should a new reader start?", votes: 9 },
  { text: "What does Romans 8:28 mean in hard seasons?", votes: 17 },
  { text: "Can doubt and faith live together?", votes: 13 },
];

/** Votes on the phone set how large each question is on the screen beside it. */
export function AudienceScene(): React.ReactElement {
  const [votes, setVotes] = useState(ASKED.map((q) => q.votes));
  const [counted, setCounted] = useState(false);
  const section = useRef<HTMLElement>(null);
  const top = Math.max(...votes);

  useEffect(() => {
    const el = section.current;
    if (!el) return;
    const seen = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        setCounted(true);
        seen.disconnect();
      },
      { rootMargin: "0px 0px -50% 0px" },
    );
    seen.observe(el);
    return () => seen.disconnect();
  }, []);

  return (
    <section ref={section} className="audience" aria-labelledby="engage-title">
      <div className="feature-inner">
        <header className="feature-head">
          <h2 id="engage-title">Kairo Engage</h2>
          <p>
            People scan a code and ask questions or vote in polls from their own
            phones, with no app and no account. You choose what goes on screen.
          </p>
        </header>
        <div className="audience-pair">
          <figure>
            <div className="audience-screen">
              <p>Your questions</p>
              <ul>
                {ASKED.map((q, i) => (
                  <li
                    key={q.text}
                    style={{ "--size": (counted ? votes[i] / top : 0.45).toFixed(3) } as React.CSSProperties}
                    data-top={votes[i] === top}
                  >
                    {q.text} <b>{votes[i]}</b>
                  </li>
                ))}
              </ul>
            </div>
            <figcaption>On the big screen</figcaption>
          </figure>
          <figure>
            <div className="audience-phone">
              <p>Vote for a question</p>
              <ul>
                {ASKED.map((q, i) => (
                  <li key={q.text}>
                    <button type="button" onClick={() => setVotes((v) => v.map((n, j) => (j === i ? n + 1 : n)))}>
                      <span>{q.text}</span>
                      <b aria-label={`${votes[i]} votes`}>
                        <ChevronUp aria-hidden="true" />
                        {votes[i]}
                      </b>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
            <figcaption>On each person’s phone. Try a vote.</figcaption>
          </figure>
        </div>
      </div>
    </section>
  );
}
