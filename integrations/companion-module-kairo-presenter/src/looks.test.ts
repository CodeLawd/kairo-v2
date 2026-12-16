import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ALL_SCREENS, lookActive, type Looks } from './looks.js'

const looks: Looks = {
	items: [
		{ id: 's1', name: 'Full', kind: 'scripture' },
		{ id: 'l1', name: 'Lower third', kind: 'lyrics' },
	],
	screens: [
		{ id: 'main', name: 'Main', scripture: 's1', lyrics: 'l1' },
		{ id: 'stream', name: 'Stream', scripture: 's1', lyrics: null },
	],
}

test('a look is active on a screen using it, and on all only when every screen does', () => {
	assert.ok(lookActive(looks, 'l1', 'main'))
	assert.ok(!lookActive(looks, 'l1', 'stream'))
	assert.ok(!lookActive(looks, 'l1', ALL_SCREENS))
	assert.ok(lookActive(looks, 's1', ALL_SCREENS))
	assert.ok(!lookActive(looks, 'deleted', ALL_SCREENS))
	assert.ok(!lookActive({ ...looks, screens: [] }, 's1', ALL_SCREENS))
	assert.ok(!lookActive(undefined, 's1', 'main'))
})
