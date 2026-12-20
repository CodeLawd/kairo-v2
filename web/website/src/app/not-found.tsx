import Link from "next/link";
import {
  SubpageShell,
  subpageContainer as container,
} from "@/components/landing/SubpageShell";

export default function NotFound(): React.ReactElement {
  return (
    <SubpageShell>
      <section className="mc-subpage-hero pt-[clamp(124px,15vh,172px)] pb-[clamp(64px,8vh,104px)] text-[var(--dark-text)]">
        <div className={container}>
          <h1 className="max-w-[18ch] text-[clamp(2.5rem,5vw,4rem)] leading-[1.04] font-medium tracking-[-0.036em] text-[var(--dark-text)]">
            This page is not on air.
          </h1>
          <p className="mt-5 max-w-[50ch] t-body leading-[1.58] text-[var(--dark-text-muted)] text-pretty">
            The link may have moved or the address may have a typo. Return to
            the Kairo overview or jump straight to the latest desktop builds.
          </p>
          <div className="mt-8 flex flex-wrap items-center gap-4">
            <Link
              href="/"
              className="landing-press inline-flex min-h-12 items-center rounded-[var(--radius-control)] bg-[var(--accent)] px-6 t-body font-medium text-white hover:bg-[var(--accent-hover)]"
            >
              Return to Kairo home
            </Link>
            <Link
              href="/changelog"
              className="landing-press inline-flex min-h-12 items-center px-3 t-body font-medium text-[var(--dark-text)] underline decoration-[var(--dark-line)] underline-offset-4 hover:text-[var(--accent-on-dark)]"
            >
              Read the changelog
            </Link>
          </div>
        </div>
      </section>
    </SubpageShell>
  );
}
