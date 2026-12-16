/** The repository that holds Kairo's releases. Installed apps never name it:
 *  they read `/updates` here, which redirects to it, so releases can move
 *  with one change to this line. Releases from 2.2.2 onward are here. */
export const RELEASE_REPO = 'CodeLawd/kairo-v2'

const RELEASES = `https://github.com/${RELEASE_REPO}/releases`

/** A bare release file name or tag, as the update feeds list them. */
const bare = (s: string) => /^[A-Za-z0-9._-]+$/.test(s) && !s.includes('..')

/** Where `/updates/<path>` goes, or null for anything that is not a feed,
 *  an asset of the latest release, or an asset of a tagged release. */
export function updatesTarget(path: string[]): string | null {
  if (path.length === 3 && path[0] === 'latest' && path[1] === 'download' && bare(path[2])) {
    return `${RELEASES}/latest/download/${path[2]}`
  }
  if (path.length === 3 && path[0] === 'download' && /^v[0-9A-Za-z.-]+$/.test(path[1]) && bare(path[1]) && bare(path[2])) {
    const legacy = /^v(?:[01]\.\d+\.\d+|2\.(?:[01]\.\d+|2\.[01]))$/.test(path[1])
    if (legacy) return `https://github.com/CodeLawd/kairo-presenter/releases/download/${path[1]}/${path[2]}`
    return `${RELEASES}/download/${path[1]}/${path[2]}`
  }
  return null
}

/** Whether a release file can be downloaded: GitHub answers a HEAD for a
 *  published asset with a redirect to its storage, and a draft's or a
 *  missing one with 404. Unknown (a network failure) counts as missing. */
export async function assetExists(url: string, fetcher: typeof fetch = fetch): Promise<boolean> {
  try {
    const response = await fetcher(url, { method: 'HEAD', redirect: 'manual', signal: AbortSignal.timeout(3_000) })
    return response.status === 302 || response.status === 200
  } catch {
    return false
  }
}

/** The release list as Atom, for release notes. */
export const releasesAtom = `${RELEASES}.atom`

export const releasesPage = RELEASES
