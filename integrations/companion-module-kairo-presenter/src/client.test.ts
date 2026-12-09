import { test } from 'node:test'
import assert from 'node:assert/strict'
import { backoffMs, sameFingerprint, target } from './client.js'

const FP = 'AB:'.repeat(31) + 'AB'

test('fingerprints compare by value, never empty', () => {
	assert.ok(sameFingerprint(FP, FP.toLowerCase().replace(/:/g, '')))
	assert.ok(!sameFingerprint(FP, 'CD:'.repeat(31) + 'CD'))
	assert.ok(!sameFingerprint('', ''))
})

test('a discovered device wins over the manual address', () => {
	assert.deepEqual(target('10.0.0.5:47800', 'ignored', 1), { host: '10.0.0.5', port: 47800 })
	assert.deepEqual(target('[fe80::1]:9000', '', 0), { host: 'fe80::1', port: 9000 })
	assert.deepEqual(target(null, ' booth.local ', ''), { host: 'booth.local', port: 47800 })
	assert.equal(target(null, '', 47800), null)
})

test('reconnects back off to ten seconds', () => {
	assert.deepEqual([0, 1, 2, 3, 9].map(backoffMs), [1000, 2000, 5000, 10000, 10000])
})
