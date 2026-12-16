import assert from 'node:assert/strict'
import test from 'node:test'
import { assetExists, RELEASE_REPO, updatesTarget } from './releases.ts'

const base = `https://github.com/${RELEASE_REPO}/releases`

test('feeds and assets map to the same path on the release repository', () => {
  assert.equal(updatesTarget(['latest', 'download', 'latest-mac.yml']), `${base}/latest/download/latest-mac.yml`)
  assert.equal(updatesTarget(['download', 'v2.3.0', 'Kairo-2.3.0-arm64-mac.zip']), `${base}/download/v2.3.0/Kairo-2.3.0-arm64-mac.zip`)
  assert.equal(updatesTarget(['download', 'v2.2.1', 'Kairo-2.2.1-arm64-mac.zip']), 'https://github.com/CodeLawd/kairo-presenter/releases/download/v2.2.1/Kairo-2.2.1-arm64-mac.zip')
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

test('a release file exists only when GitHub redirects to it', async () => {
  const answer = (status: number) => (async () => new Response(null, { status })) as typeof fetch
  assert.equal(await assetExists(`${base}/download/v2.2.0/Kairo-2.2.0.dmg`, answer(302)), true)
  assert.equal(await assetExists(`${base}/download/v2.2.0/Kairo-2.2.0.dmg`, answer(404)), false)
  const offline = (async () => { throw new Error('offline') }) as typeof fetch
  assert.equal(await assetExists(`${base}/download/v2.2.0/Kairo-2.2.0.dmg`, offline), false)
})
