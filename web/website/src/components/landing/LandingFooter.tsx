import Image from "next/image";
import Link from "next/link";
import { Logo } from "@/components/brand/Logo";

const LINKS = [
  ["Features", "/#product"],
  ["Screens", "/#screens"],
  ["Imagine", "/#imagine"],
  ["Engage", "/#engage"],
  ["Specs", "/#specs"],
  ["Questions", "/#questions"],
  ["Download", "/#get"],
  ["Changelog", "/changelog"],
  ["Sign in", "/login"],
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function LandingFooter({
  light = false,
}: {
  light?: boolean;
}): React.ReactElement {
  if (light) {
    return (
      <footer className="bg-[var(--surface)] pt-16 pb-12 text-[var(--text)]">
        <div className={container}>
          <div className="flex flex-col justify-between gap-10 md:flex-row md:items-start">
            <div>
              <Logo href="/#top" height={24} tone="dark" />
              <p className="mt-4 max-w-[40ch] t-sm leading-[1.6] text-[var(--text-muted)]">
                Live presentation software for churches, events and broadcast.
              </p>
            </div>

            <nav
              className="flex flex-wrap gap-x-6 gap-y-1 md:max-w-[520px] md:justify-end"
              aria-label="Footer navigation"
            >
              {LINKS.map(([text, href]) => (
                <Link
                  className="inline-flex min-h-11 items-center t-sm font-medium text-[var(--text-muted)] transition-colors duration-150 hover:text-[var(--text)]"
                  href={href}
                  key={href}
                >
                  {text}
                </Link>
              ))}
            </nav>
          </div>

          <div className="mt-12 flex flex-wrap items-center justify-between gap-4 border-t border-[var(--line)] pt-6 t-sm text-[var(--text-muted)]">
            <small className="t-sm">
              © {new Date().getFullYear()} Kairo Presenter. All rights reserved.
            </small>
            <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
              <Link
                className="inline-flex min-h-11 items-center transition-colors hover:text-[var(--text)]"
                href="/privacy"
              >
                Privacy
              </Link>
              <Link
                className="inline-flex min-h-11 items-center transition-colors hover:text-[var(--text)]"
                href="/terms"
              >
                Terms
              </Link>
              <a
                className="inline-flex min-h-11 items-center transition-colors hover:text-[var(--text)]"
                href="#top"
              >
                Back to top ↑
              </a>
            </div>
          </div>
        </div>
      </footer>
    );
  }

  return (
    <footer className="bg-[var(--dark-bg)] pt-16 pb-12 text-[var(--dark-text)]">
      <div className={`${container} flex flex-col items-center text-center`}>
        <Image
          src="/brand/Stacked-Off-white.png"
          alt="Kairo"
          width={72}
          height={47}
        />
        <p className="mt-5 max-w-[44ch] t-sm leading-[1.6] text-[var(--dark-text-muted)]">
          Native presentation software for macOS, Windows, and Linux.
        </p>
        <nav
          className="mt-8 flex flex-wrap justify-center gap-x-6 gap-y-1"
          aria-label="Footer navigation"
        >
          {LINKS.map(([text, href]) => (
            <Link
              className="inline-flex min-h-11 items-center px-1 t-sm font-medium text-[var(--dark-text)] transition-colors duration-150 hover:text-[var(--accent-on-dark)]"
              href={href}
              key={href}
            >
              {text}
            </Link>
          ))}
        </nav>
        <div className="mt-12 flex flex-wrap items-center justify-center gap-x-6 gap-y-1 t-sm text-[var(--dark-text-muted)]">
          <small className="inline-flex min-h-11 items-center t-sm">
            © {new Date().getFullYear()} Kairo Presenter
          </small>
          <Link
            className="inline-flex min-h-11 items-center transition-colors hover:text-white"
            href="/privacy"
          >
            Privacy
          </Link>
          <Link
            className="inline-flex min-h-11 items-center transition-colors hover:text-white"
            href="/terms"
          >
            Terms
          </Link>
          <a
            className="inline-flex min-h-11 items-center transition-colors hover:text-white"
            href="#top"
          >
            Back to top ↑
          </a>
        </div>
      </div>
    </footer>
  );
}
