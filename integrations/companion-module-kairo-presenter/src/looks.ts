/** Kairo's saved themes, its screens, and the theme each screen uses. */
export interface Looks {
	items: { id: string; name: string; kind: 'scripture' | 'lyrics' }[]
	screens: { id: string; name: string; scripture?: string | null; lyrics?: string | null }[]
}

/** The screen choice that means every screen. */
export const ALL_SCREENS = 'all'

export function lookLabel(look: Looks['items'][number]): string {
	return `${look.name} (${look.kind === 'lyrics' ? 'lyrics' : 'scripture'})`
}

/** The screen uses the look; for every screen, all of them do. */
export function lookActive(looks: Looks | undefined, lookId: unknown, screenId: unknown): boolean {
	const look = looks?.items.find((l) => l.id === lookId)
	if (!looks || !look) return false
	const screens = looks.screens.filter((s) => screenId === ALL_SCREENS || s.id === screenId)
	return screens.length > 0 && screens.every((s) => s[look.kind] === look.id)
}
