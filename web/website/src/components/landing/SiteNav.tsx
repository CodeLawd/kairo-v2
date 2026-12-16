"use client";

import Link from "next/link";
import { useEffect, useRef, useState } from "react";
import { Logo } from "@/components/brand/Logo";
import { SessionLink, useSignedIn } from "@/components/landing/SessionNavLink";

const SECTIONS = [
  ["Features", "product"],
  ["Screens", "screens"],
  ["Imagine", "imagine"],
  ["Engage", "engage"],
  ["Specs", "specs"],
  ["Questions", "questions"],
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1440px] md:w-[calc(100%-64px)] xl:w-[calc(100%-80px)]";

export function SiteNav({
  home = false,
}: {
  home?: boolean;
}): React.ReactElement {
  const signedIn = useSignedIn();
  const [scrolled, setScrolled] = useState(false);
  const [current, setCurrent] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const headerRef = useRef<HTMLElement>(null);

  useEffect(() => {
    let frame = 0;
    const update = (): void => {
      frame = 0;
      setScrolled(window.scrollY > 8);
    };
    const onScroll = (): void => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    update();
    window.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("scroll", onScroll);
    };
  }, []);

  useEffect(() => {
    if (!home) return;
    const targets = SECTIONS.map(([, id]) => document.getElementById(id)).filter(
      (el): el is HTMLElement => el !== null,
    );
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) setCurrent(entry.target.id);
          else setCurrent((id) => (id === entry.target.id ? null : id));
        }
      },
      { rootMargin: "-45% 0px -45% 0px" },
    );
    targets.forEach((el) => observer.observe(el));
    return () => observer.disconnect();
  }, [home]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent): void => {
      if (e.key !== "Escape") return;
      setOpen(false);
      menuButton.current?.focus();
    };
    const onPointer = (e: PointerEvent): void => {
      if (!headerRef.current?.contains(e.target as Node)) setOpen(false);
    };
    const wide = window.matchMedia("(min-width: 768px)");
    const onWide = (): void => {
      if (wide.matches) setOpen(false);
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onPointer);
    wide.addEventListener("change", onWide);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onPointer);
      wide.removeEventListener("change", onWide);
    };
  }, [open]);

  const href = (id: string): string => (home ? `#${id}` : `/#${id}`);
  const close = (): void => setOpen(false);

  return (
    <header
      ref={headerRef}
      className="landing-nav fixed inset-x-0 top-0 z-50 text-[var(--dark-text)]"
      data-scrolled={scrolled || open}
    >
      <div
        className={`${home ? "mx-auto w-[90vw]" : container} flex h-full items-center gap-4 md:gap-8`}
      >
        <Logo
          href={home ? "#top" : "/"}
          height={26}
          tone="light"
          priority
          className="shrink-0"
        />

        <nav
          className="m-auto hidden items-center gap-6 md:flex"
          aria-label="Main navigation"
        >
          {SECTIONS.map(([text, id]) => (
            <Link
              className="landing-press landing-nav-link inline-flex min-h-11 items-center t-sm font-medium whitespace-nowrap"
              aria-current={current === id ? "location" : undefined}
              href={href(id)}
              key={id}
            >
              {text}
            </Link>
          ))}
        </nav>

        <div className="ml-auto flex items-center gap-3 md:ml-0 md:gap-4">
          <span className="hidden md:contents">
            <SessionLink signedIn={signedIn} variant="text" />
          </span>
          {!home && (
            <Link
              className="landing-press inline-flex min-h-11 shrink-0 items-center rounded-[var(--radius-control)] bg-[var(--accent)] px-4 t-sm font-medium text-white hover:bg-[var(--accent-hover)]"
              href="/#get"
              onClick={close}
            >
              Download
            </Link>
          )}
          <button
            ref={menuButton}
            type="button"
            className="landing-press landing-menu-button -mr-2 grid size-11 place-items-center rounded-[var(--radius-control)] md:hidden"
            aria-expanded={open}
            aria-controls="site-menu"
            aria-label={open ? "Close menu" : "Open menu"}
            onClick={() => setOpen((o) => !o)}
          >
            <span aria-hidden="true" />
            <span aria-hidden="true" />
          </button>
        </div>
      </div>

      <div
        id="site-menu"
        className="landing-menu md:hidden"
        data-open={open}
        inert={!open}
      >
        <nav className={`${container} pt-2 pb-6`} aria-label="Menu">
          <ul>
            {SECTIONS.map(([text, id]) => (
              <li key={id}>
                <Link
                  className="landing-press flex min-h-12 items-center text-[22px] font-medium tracking-[-0.025em] text-[var(--dark-text)]"
                  aria-current={current === id ? "location" : undefined}
                  href={href(id)}
                  onClick={close}
                >
                  {text}
                </Link>
              </li>
            ))}
            <li>
              <Link
                className="landing-press flex min-h-12 items-center text-[22px] font-medium tracking-[-0.025em] text-[var(--dark-text)]"
                href="/changelog"
                onClick={close}
              >
                Changelog
              </Link>
            </li>
          </ul>
          <div className="mt-4 border-t border-[var(--dark-line)] pt-4">
            <SessionLink
              signedIn={signedIn}
              variant="text"
              className="!justify-start"
              onClick={close}
            />
          </div>
        </nav>
      </div>
    </header>
  );
}
