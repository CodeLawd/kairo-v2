const REPLACEMENTS = [
  {
    job: "Presentation & lyrics",
    before: "Legacy desktop presenter",
    kairo: "Native 60 fps slide, lyric, and media engine",
  },
  {
    job: "Scripture cueing",
    before: "Manual verse lookup under pressure",
    kairo: "Live audio recognition plus offline Bibles",
  },
  {
    job: "Motion backgrounds",
    before: "Separate stock loop subscription",
    kairo: "Kairo Imagine motion stills and colour loops",
  },
  {
    job: "Audience Q&A & polls",
    before: "Third-party browser Q&A tool",
    kairo: "Built-in Engage with web moderators",
  },
  {
    job: "Service capture & notes",
    before: "External recorder and manual recaps",
    kairo: "1080p60 ProRes/H.264 Capture and sermon recaps",
  },
] as const;

const CAPABILITIES = [
  {
    title: "Lyrics, arrangements, and bilingual sets",
    body: "Group verses and choruses into reusable arrangements, show translated lines underneath every lyric slide automatically, and log every song for quarterly CCLI reporting.",
  },
  {
    title: "PowerPoint, PDF, live cameras, and web layers",
    body: "Import sermon decks with original pictures, fonts, and effects in a zoomable grid. Layer live camera feeds full screen, picture-in-picture, or split screen, or place live web pages behind text.",
  },
  {
    title: "Screen Looks and Theme Editor",
    body: "Build custom Looks per output with text, shapes, images, video, and countdown timers. Switch any audience screen Look live on air and watch active text redraw cleanly.",
  },
  {
    title: "Bitfocus Companion and Stream Deck control",
    body: "Pair your Stream Deck over encrypted local discovery. Trigger Next, Previous, Clear all, layer clear, video play/pause, and Look switches with live button tally feedback.",
  },
  {
    title: "Broadcast Capture and Sermon Recaps",
    body: "Record any screen, NDI feed, or video card on Mac to H.264, HEVC, or ProRes at up to 1080p60 with audio, and turn transcribed messages into editable, shareable PDF recaps.",
  },
] as const;

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";

export function PlatformOverview(): React.ReactElement {
  return (
    <section
      id="platform"
      aria-labelledby="platform-title"
      className="bg-[var(--surface)] py-[clamp(72px,9vw,120px)] text-[var(--text)]"
    >
      <div
        className={`${container} grid gap-14 lg:grid-cols-[minmax(0,0.92fr)_minmax(0,1.08fr)] lg:items-start lg:gap-16`}
      >
        {/* Left column: editorial thesis + structured replacement ledger */}
        <div className="lg:sticky lg:top-24">
          <h2
            id="platform-title"
            className="t-heading leading-[1.08] font-medium tracking-[-0.032em] text-[var(--text)] text-balance"
          >
            More than slides. One engine for the whole booth.
          </h2>

          <p className="mt-5 max-w-[54ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
            Most rooms stitch together five separate tools by Sunday morning.
            Kairo consolidates presentation, live Scripture listening, motion
            visuals, audience Q&amp;A, and broadcast outputs into{" "}
            <span className="kairo-cue">one native engine</span> built in Rust
            for macOS, Windows, and Linux.
          </p>

          {/* Structured booth stack ledger (table rules do real structural work) */}
          <div className="mt-10 overflow-x-auto rounded-[var(--radius-panel)] bg-[var(--bg)] p-5 sm:p-6">
            <table className="w-full border-collapse text-left">
              <thead>
                <tr className="border-b border-[var(--line)] t-sm font-semibold text-[var(--text)]">
                  <th scope="col" className="pb-3 pr-4 font-semibold">
                    Booth job
                  </th>
                  <th scope="col" className="pb-3 pr-4 font-semibold text-[var(--text-muted)]">
                    Typical patchwork
                  </th>
                  <th scope="col" className="pb-3 font-semibold text-[var(--accent)]">
                    Inside Kairo
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[var(--line)] t-sm">
                {REPLACEMENTS.map((row) => (
                  <tr key={row.job}>
                    <th
                      scope="row"
                      className="py-3.5 pr-4 align-top font-medium text-[var(--text)]"
                    >
                      {row.job}
                    </th>
                    <td className="py-3.5 pr-4 align-top text-[var(--text-muted)]">
                      {row.before}
                    </td>
                    <td className="py-3.5 align-top font-medium text-[var(--text)]">
                      {row.kairo}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>

        {/* Right column: unboxed editorial specification stack */}
        <div className="space-y-8 lg:pt-2">
          {CAPABILITIES.map(({ title, body }) => (
            <div
              key={title}
              className="rounded-[var(--radius-panel)] bg-[var(--bg)] p-6 sm:p-8"
            >
              <h3 className="t-body font-semibold tracking-[-0.01em] text-[var(--text)]">
                {title}
              </h3>
              <p className="mt-2.5 max-w-[60ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
                {body}
              </p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
