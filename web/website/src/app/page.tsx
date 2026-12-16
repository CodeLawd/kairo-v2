import type { Metadata, Viewport } from "next";
import {
  isIndexable,
  siteUrl,
  siteName,
  siteTitle,
  siteDescription,
  socialImage,
} from "@/lib/seo";

import Image from "next/image";
import { HeroDownload } from "@/components/landing/HeroDownload";
import { SiteNav } from "@/components/landing/SiteNav";
import { LandingFooter } from "@/components/landing/LandingFooter";
import { AudienceScene } from "@/components/landing/AudienceScene";
import { ImagineScene } from "@/components/landing/ImagineScene";
import { Show } from "@/components/landing/Show";
import "./landing.css";

export const viewport: Viewport = { themeColor: "#05070D" };

export const metadata: Metadata = {
  alternates: { canonical: "/" },
  robots: {
    index: isIndexable,
    follow: true,
    googleBot: {
      index: isIndexable,
      follow: true,
      "max-image-preview": "large",
      "max-snippet": -1,
      "max-video-preview": -1,
    },
  },
  openGraph: {
    title: siteTitle,
    description: siteDescription,
    url: "/",
    siteName,
    type: "website",
    locale: "en_US",
    images: [socialImage],
  },
};

const container =
  "mx-auto w-[calc(100%-32px)] max-w-[1200px] md:w-[calc(100%-64px)] xl:w-[calc(100%-96px)]";
const lightHeading =
  "t-heading font-semibold text-[var(--text)] text-balance";
const section = "py-[clamp(72px,9vw,120px)]";

const downloads = [
  {
    name: "Apple Silicon",
    system: "macOS",
    detail: "Apple Silicon (macOS 11 or later)",
    format: ".dmg",
    platform: "mac-arm64",
  },
  {
    name: "Intel Mac",
    system: "macOS",
    detail: "Intel Mac (macOS 11 or later)",
    format: ".dmg",
    platform: "mac-x64",
  },
  {
    name: "Windows",
    system: "Windows",
    detail: "Windows 10 or later (64-bit)",
    format: ".exe",
    platform: "windows-x64",
  },
  {
    name: "Linux",
    system: "Linux",
    detail: "Linux AppImage (64-bit)",
    format: ".AppImage",
    platform: "linux-x64",
  },
];

const specs = [
  ["Screens", "Projectors, TVs and LED walls, each with its own look"],
  ["Stream and broadcast", "Up to four NDI feeds, Blackmagic DeckLink, and Syphon on Mac"],
  ["Control", "Keyboard, clicker, or a Stream Deck through Bitfocus Companion"],
  ["Sound", "One channel from your desk is enough, Dante included"],
  ["Bibles", "KJV, BBE and BSB built in, with more translations online"],
  ["Songs", "Arrangements, bilingual lines and CCLI reporting"],
  ["Recording", "Any screen on Mac, up to 1080p60"],
  ["After the service", "The sermon transcript becomes a recap you can edit and share as a PDF"],
  ["Without internet", "Lyrics, slides, media, built-in Bibles and every output keep running"],
  ["Computers", "Mac with Apple silicon or Intel, Windows 10 or later, and Linux"],
] as const;

const questions = [
  {
    question: "Can Kairo replace our existing presentation software completely?",
    answer:
      "Yes. Kairo is a standalone native presentation and live production app. It drives connected displays, stage confidence monitors, lobby playlists, up to four NDI feeds, Blackmagic DeckLink SDI video cards, and Syphon directly from one booth computer.",
  },
  {
    question: "Does an operator still control what goes live during a sermon?",
    answer:
      "Yes. Live Scripture recognition transcribes the audio feed, catches direct citations and paraphrases, and places formatted slides in your queue for one-click approval. Optional automatic output with a countdown is available when your team wants it.",
  },
  {
    question: "Does Kairo work with Stream Deck and broadcast switchers?",
    answer:
      "Yes. Pair Bitfocus Companion over encrypted local discovery to control Next, Previous, Clear all, layer clear, video play and pause, and live Screen Look switches from a Stream Deck with button tally feedback. Output clean lower thirds via NDI, DeckLink SDI, or Syphon.",
  },
  {
    question: "How do motion backgrounds and Kairo Imagine work?",
    answer:
      "Kairo includes free animated colour loops out of the box. Connect your OpenAI key once on your Kairo account to generate worship backgrounds, sermon series graphics, and multi-slide decks inside Imagine, and set generated stills gently in motion without storing large video files.",
  },
  {
    question: "How does congregation Q&A and live polling work?",
    answer:
      "With Engage, display a QR code or short join code on screen. People join in their mobile browser with no app or account to submit questions, upvote, and vote in live polls. Email-invited moderators approve and reply on the web, and only the booth sends anything to screen.",
  },
  {
    question: "What works offline if sanctuary internet drops?",
    answer:
      "Connected screens, NDI and DeckLink outputs, local media, PowerPoint and PDF slide decks, lyrics, and built-in KJV, BBE, and BSB Bibles all run completely offline. Live sermon transcription uses Deepgram and needs an internet connection.",
  },
];

export default function HomePage(): React.ReactElement {
  return (
    <>
      <a
        className="absolute -top-20 left-6 z-[100] rounded-[var(--radius-control)] bg-white px-5 py-3 t-sm font-medium text-[var(--text)] focus:top-3"
        href="#main"
      >
        Skip to content
      </a>
      <SiteNav home />

      <div className="landing relative z-10 min-h-screen" id="top">
        <script
          type="application/ld+json"
          dangerouslySetInnerHTML={{
            __html: JSON.stringify({
              "@context": "https://schema.org",
              "@graph": [
                {
                  "@type": "Organization",
                  "@id": `${siteUrl}/#organization`,
                  name: siteName,
                  alternateName: "Kairo",
                  url: siteUrl,
                },
                {
                  "@type": "WebSite",
                  "@id": `${siteUrl}/#website`,
                  name: siteName,
                  alternateName: "Kairo",
                  url: siteUrl,
                  inLanguage: "en",
                  publisher: { "@id": `${siteUrl}/#organization` },
                },
                {
                  "@type": "SoftwareApplication",
                  "@id": `${siteUrl}/#software`,
                  name: siteName,
                  alternateName: "Kairo",
                  url: siteUrl,
                  description: siteDescription,
                  applicationCategory: "MultimediaApplication",
                  operatingSystem: "macOS, Windows, Linux",
                  image: `${siteUrl}${socialImage.url}`,
                  downloadUrl: `${siteUrl}/#get`,
                  publisher: { "@id": `${siteUrl}/#organization` },
                  featureList: [
                    "Native presentation engine for macOS, Windows, and Linux",
                    "Lyrics, bilingual translations, Scripture, slides, live cameras, and web layers",
                    "Multi-screen Looks, stage confidence monitors, and lobby playlists",
                    "Up to four NDI feeds, Blackmagic DeckLink SDI, and Syphon output",
                    "Bitfocus Companion and Stream Deck remote control",
                    "Live Scripture recognition and sermon recaps",
                    "Kairo Imagine motion backgrounds, graphics, and slide decks",
                    "1080p60 ProRes, HEVC, and H.264 output capture",
                    "PowerPoint and PDF slide deck import",
                    "CCLI song reporting",
                    "Built-in live audience Q&A and polls with web moderation",
                  ],
                },
                {
                  "@type": "FAQPage",
                  "@id": `${siteUrl}/#questions`,
                  mainEntity: questions.map(({ question, answer }) => ({
                    "@type": "Question",
                    name: question,
                    acceptedAnswer: { "@type": "Answer", text: answer },
                  })),
                },
              ],
            }).replace(/</g, "\u003c"),
          }}
        />

        <main id="main">
          <Show download={<HeroDownload builds={downloads} variant="hero" />} />
          {/* Each of these holds still while the next one slides over it */}
          <div id="imagine" className="handoff">
            <ImagineScene />
          </div>
          <div id="engage" className="handoff">
            <AudienceScene />
          </div>

          <div className="over">
            <section id="specs" className="specs" aria-labelledby="specs-title">
              <h2 id="specs-title">Fits the gear you already have.</h2>
              <dl>
                {specs.map(([name, detail]) => (
                  <div key={name}>
                    <dt>{name}</dt>
                    <dd>{detail}</dd>
                  </div>
                ))}
              </dl>
            </section>

            <section
              className={`bg-[var(--bg)] text-[var(--text)] ${section} !pt-0`}
              id="questions"
              aria-labelledby="questions-title"
            >
              <div
                className={`${container} grid gap-12 lg:grid-cols-[minmax(0,0.72fr)_minmax(0,1.28fr)] lg:items-start lg:gap-16`}
              >
                <div className="lg:sticky lg:top-28">
                  <h2 className={lightHeading} id="questions-title">
                    Questions teams ask first
                  </h2>
                </div>
                <div className="border-t border-[var(--line)]">
                  {questions.map(({ question, answer }) => (
                    <details
                      className="landing-faq group border-b border-[var(--line)]"
                      key={question}
                    >
                      <summary className="landing-press flex min-h-14 cursor-pointer list-none items-center justify-between gap-5 py-5 t-body font-medium tracking-[-0.01em] text-[var(--text)] transition-colors duration-150 hover:text-[var(--accent)] [&::-webkit-details-marker]:hidden">
                        {question}
                        <span
                          className="grid size-8 shrink-0 place-items-center text-xl leading-none font-normal text-[var(--text-muted)] transition-[transform,color] duration-200 ease-[var(--ease-out)] group-hover:text-[var(--text)] group-open:rotate-45"
                          aria-hidden="true"
                        >
                          +
                        </span>
                      </summary>
                      <p className="mb-6 max-w-[62ch] t-body leading-[1.58] text-[var(--text-muted)] text-pretty">
                        {answer}
                      </p>
                    </details>
                  ))}
                </div>
              </div>
            </section>

          </div>

          {/* Already in place underneath; the questions lift away from it */}
          <div className="curtain">
            <div id="get" className="curtain-anchor" />
            <section className="finale landing-dark" aria-labelledby="get-title">
              <Image src="/images/hero-sanctuary.jpg" alt="" fill sizes="100vw" />
              <div className="finale-screen">
                <h2 id="get-title">See you Sunday.</h2>
              </div>
              <div className="finale-get">
                <HeroDownload builds={downloads} />
              </div>
            </section>
          </div>
        </main>

        <LandingFooter light />
      </div>
    </>
  );
}
