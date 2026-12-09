import assert from 'node:assert/strict'
import test from 'node:test'
import { RELEASE_REPO, updatesTarget } from './releases.ts'

const base = `https://github.com/${RELEASE_REPO}/releases`

test('feeds and assets map to the same path on the release repository', () => {
  assert.equal(updatesTarget(['latest', 'download', 'latest-mac.yml']), `${base}/latest/download/latest-mac.yml`)
  assert.equal(updatesTarget(['download', 'v2.3.0', 'Kairo-2.3.0-arm64-mac.zip']), `${base}/download/v2.3.0/Kairo-2.3.0-arm64-mac.zip`)
})

test('anything else is not redirected', () => {
  for (const path of [
    [],
    ['latest'],
    ['latest', 'download'],
    ['latest', 'download', '..'],
    ['latest', 'download', 'a', 'b'],
    ['download', '2.3.0', 'Kairo.dmg'],
    ['download', 'v2.3.0', 'https:'],
    ['tag', 'v2.3.0'],
    ['latest', 'download', 'evil.com%2Fx'],
  ]) {
    assert.equal(updatesTarget(path), null, path.join('/'))
  }
})
