import Image from "next/image";

const ROOMS = [
  {
    name: "Houses of worship",
    summary:
      "Run full Sunday services offline: bilingual lyric arrangements, built-in KJV, BBE, and BSB Bibles, live Scripture listening, automatic CCLI logs, and shareable PDF sermon recaps.",
    details: "Works offline on one church activation key across booth machines.",
  },
  {
    name: "Conferences and live events",
    summary:
      "Import PowerPoint and PDF decks with original fonts and effects intact, layer live cameras picture-in-picture or split screen, show live web pages behind text, and host live Q&A and polls.",
    details: "Standard clicker support steps cleanly through slides, lyrics, or Scripture.",
  },
  {
    name: "Broadcast and streaming booths",
    summary:
      "Send up to four NDI feeds, Blackmagic DeckLink SDI outputs, and Syphon with dedicated lower-third Looks. Pair Bitfocus Companion on a Stream Deck and capture 1080p60 ProRes or H.264 on Mac.",
    details: "Pick individual channels from Dante or multi-channel audio interfaces.",
  },
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function RoomsShowcase(): React.ReactElement {
  return (
    <section
      id="rooms"
      aria-labelledby="rooms-title"
      className="bg-[var(--surface)] py-[clamp(72px,9vw,120px)] text-[var(--text)]"
    >
      <div className={container}>
        {/* Asymmetric editorial header + real booth photograph */}
        <div className="grid items-end gap-10 lg:grid-cols-[minmax(0,0.9fr)_minmax(0,1.1fr)] lg:gap-14">
          <div>
            <h2
              id="rooms-title"
              className="t-heading leading-[1.08] font-medium tracking-[-0.032em] text-[var(--text)] text-balance"
            >
              Built for churches, conferences, and broadcast booths.
            </h2>
            <p className="mt-5 max-w-[52ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              One volunteer running a portable sanctuary and a full crew routing
              SDI and NDI across campuses share the same fast native workspace.
            </p>
          </div>

          <div className="overflow-hidden rounded-[var(--radius-stage)] bg-[var(--dark-bg)]">
            <Image
              src="/images/changelog-booth.jpg"
              alt="Production console overlooking an auditorium from the tech booth"
              width={1376}
              height={768}
              sizes="(min-width: 1024px) 55vw, 96vw"
              className="aspect-[1376/768] h-auto w-full object-cover"
            />
          </div>
        </div>

        {/* Varied-width architectural breakdown (no equal 3-up icon boxes) */}
        <div className="mt-12 grid gap-6 lg:grid-cols-12">
          <article className="rounded-[var(--radius-panel)] bg-[var(--bg)] p-7 sm:p-8 lg:col-span-5">
            <h3 className="t-body font-semibold tracking-[-0.01em] text-[var(--text)]">
              {ROOMS[0].name}
            </h3>
            <p className="mt-3 max-w-[56ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              {ROOMS[0].summary}
            </p>
            <p className="mt-6 t-sm font-medium text-[var(--text)]">
              {ROOMS[0].details}
            </p>
          </article>

          <article className="rounded-[var(--radius-panel)] bg-[var(--bg)] p-7 sm:p-8 lg:col-span-7">
            <h3 className="t-body font-semibold tracking-[-0.01em] text-[var(--text)]">
              {ROOMS[1].name}
            </h3>
            <p className="mt-3 max-w-[62ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
              {ROOMS[1].summary}
            </p>
            <p className="mt-6 t-sm font-medium text-[var(--text)]">
              {ROOMS[1].details}
            </p>
          </article>

          <article className="rounded-[var(--radius-panel)] bg-[var(--dark-bg)] p-7 text-[var(--dark-text)] sm:p-9 lg:col-span-12">
            <div className="grid gap-6 lg:grid-cols-[minmax(0,0.42fr)_minmax(0,0.58fr)] lg:items-center">
              <div>
                <h3 className="t-body font-semibold tracking-[-0.01em] text-[var(--dark-text)]">
                  {ROOMS[2].name}
                </h3>
                <p className="mt-3 t-sm font-medium text-[var(--accent-on-dark)]">
                  {ROOMS[2].details}
                </p>
              </div>
              <p className="max-w-[65ch] t-body leading-[1.58] text-[var(--dark-text-muted)] text-pretty">
                {ROOMS[2].summary}
              </p>
            </div>
          </article>
        </div>
      </div>
    </section>
  );
}
