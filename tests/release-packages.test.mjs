import assert from 'node:assert/strict'
import { createHash, createPublicKey, verify } from 'node:crypto'
import { readFile } from 'node:fs/promises'
import { test } from 'node:test'

const read = path => readFile(new URL('../plugins/' + path, import.meta.url))

test('downloadable packages match the signed release catalog byte for byte', async () => {
  const envelope = JSON.parse(await read('catalog-desktop.signed.json'))
  const payload = Buffer.from(envelope.payload, 'base64')
  const publicBytes = Buffer.from((await read('catalog-publisher.pub')).toString().trim(), 'base64')
  const key = createPublicKey({ format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: publicBytes.toString('base64url') } })
  assert.ok(verify(null, Buffer.concat([Buffer.from('my-simple-ai:plugin-catalog:v3\0'), payload]), key, Buffer.from(envelope.signature, 'base64')))
  const catalog = JSON.parse(payload)
  assert.equal(catalog.schemaVersion, 3)
  assert.deepEqual(catalog.plugins.map(entry => entry.id).sort(), ['chat', 'memory', 'models'])
  for (const entry of catalog.plugins) {
    const bytes = await read(entry.id + '/package.json')
    assert.equal(createHash('sha256').update(bytes).digest('hex'), entry.sha256)
    const pkg = JSON.parse(bytes)
    assert.equal(pkg.id, entry.id)
    assert.deepEqual(pkg.files, {})
    assert.equal(pkg.sidebar.worker, undefined)
    assert.equal(pkg.version, entry.version)
    assert.ok(pkg.script.length > 0 && pkg.style.length > 0)
  }
})
