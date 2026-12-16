import type { Metadata } from 'next'
import { siteUrl, siteName, siteTitle, siteDescription, socialImage } from '@/lib/seo'
import { Barlow, Inter, JetBrains_Mono, Manrope, Mona_Sans, Geist } from 'next/font/google'
import './globals.css'
import { cn } from "@/lib/utils";
import { DASHBOARD_THEME_BOOT_SCRIPT } from '@/lib/dashboard-theme-script'

const geist = Geist({subsets:['latin'],variable:'--font-sans'});

const barlow = Barlow({
  subsets: ['latin'],
  weight: ['300', '400', '500', '600'],
  variable: '--font-barlow',
  display: 'swap',
})

// The marketing site's one family: sturdy like the Kairo wordmark.
const monaSans = Mona_Sans({
  subsets: ['latin'],
  axes: ['wdth'],
  variable: '--font-mona',
  display: 'swap',
})

const manrope = Manrope({
  subsets: ['latin'],
  weight: ['300', '400', '500', '600', '700', '800'],
  variable: '--font-manrope',
  display: 'swap',
})

const jetbrainsMono = JetBrains_Mono({
  subsets: ['latin'],
  weight: ['400', '500'],
  variable: '--font-jetbrains',
  display: 'swap',
})

// The sermon recap document (preview + PDF) is set in Inter. Loaded here so
// the pdfcn web preview resolves the same face the PDF renderer embeds.
const inter = Inter({
  subsets: ['latin'],
  weight: ['400', '500', '600', '700'],
  variable: '--font-inter',
  display: 'swap',
})

export const metadata: Metadata = {
  metadataBase: new URL(siteUrl),
  title: { default: siteTitle, template: '%s · Kairo Presenter' },
  description: siteDescription,
  applicationName: siteName,
  icons: { icon: '/brand/kairo-icon.png', apple: '/brand/kairo-icon.png' },
  // Only explicitly public marketing pages should be indexed.
  robots: { index: false, follow: false },
  openGraph: {
    title: siteTitle, description: siteDescription, type: 'website',
    siteName, locale: 'en_US', images: [socialImage],
  },
  twitter: {
    card: 'summary_large_image', title: siteTitle,
    description: siteDescription, images: [socialImage],
  },
}

export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>): React.ReactElement {
  return (
    // `data-scroll-behavior` is required from Next 16 on: the framework no
    // longer forces instant scroll on navigation, and globals.css sets
    // `scroll-behavior: smooth` on html.
    // suppressHydrationWarning: the boot script sets data-dash-theme on <html>
    // before React hydrates, which is intended.
    <html
      suppressHydrationWarning
      lang="en"
      data-type="software"
      data-scroll-behavior="smooth"
      className={cn(barlow.variable, manrope.variable, monaSans.variable, jetbrainsMono.variable, inter.variable, "font-sans", geist.variable)}
    >
      <head>
        <meta name="theme-color" content="#05070D" />
        <meta name="page-type" content="software" />
        <meta name="site-kind" content="software" />
        {/* Dashboard light mode, set before first paint (no dark flash). */}
        <script dangerouslySetInnerHTML={{ __html: DASHBOARD_THEME_BOOT_SCRIPT }} />
      </head>
      <body>{children}</body>
    </html>
  )
}
