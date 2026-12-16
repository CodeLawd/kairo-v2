/** Set SITE_URL to the preferred production origin, including https://. */
const configuredUrl = process.env.SITE_URL || process.env.PUBLIC_WEB_URL || 'https://kairopresenter.com'

export const siteUrl = new URL(configuredUrl).origin
export const isIndexable = process.env.SITE_INDEXING !== 'false' &&
  process.env.NODE_ENV !== 'development' &&
  new URL(siteUrl).protocol === 'https:' &&
  (!process.env.VERCEL_ENV || process.env.VERCEL_ENV === 'production')
export const siteName = 'Kairo Presenter'
export const siteTitle = 'Kairo Presenter: Live Presentation Software for Churches and Events'
export const siteDescription =
  'Run lyrics, slides, media, multi-screen outputs, NDI and Blackmagic DeckLink feeds, live Scripture recognition, generated motion visuals, and audience Q&A from one native desktop app.'
export const socialImage = {
  url: '/brand/kairo-og.jpg',
  width: 1200,
  height: 669,
  alt: 'Kairo Presenter running live multi-screen worship presentation from a production booth.',
}
