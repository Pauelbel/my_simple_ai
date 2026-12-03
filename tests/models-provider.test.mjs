import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { test } from 'node:test'
import { listModels, testReply, localEndpoint } from '../plugins/models/provider.mjs'

test('only explicit local HTTP origins are accepted', () => {
  assert.equal(localEndpoint('http://localhost:47831/v1/'), 'http://127.0.0.1:47831/v1')
  for (const url of [
    'https://example.com/v1', 'http://192.168.1.1:1234/v1',
    'http://127.0.0.1:1/path', 'http://user:pw@127.0.0.1/v1',
    'http://127.0.0.1/v1?x=1', 'http://127.1/v1',
  ]) assert.throws(() => localEndpoint(url))
})

test('discovering a model is different from generating a reply, and generation can be retried', async t => {
  let tries = 0
  let seen
  const server = createServer(async (req, res) => {
    res.setHeader('content-type', 'application/json')
    if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'swift' }, { id: 'swift' }, { id: 'other' }] }))
    if (req.url !== '/v1/chat/completions') { res.statusCode = 404; return res.end('{}') }
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    seen = JSON.parse(Buffer.concat(chunks).toString())
    if (++tries === 1) { res.statusCode = 502; return res.end('{}') }
    res.end(JSON.stringify({ choices: [{ message: { content: 'Готово' } }] }))
  })
  t.after(() => new Promise(resolve => server.close(resolve)))
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  const url = 'http://127.0.0.1:' + server.address().port
  assert.deepEqual(await listModels(url), ['swift', 'other'])
  await assert.rejects(testReply(url, 'swift'), /HTTP 502/)
  assert.equal(await testReply(url, 'swift'), 'Готово')
  assert.equal(seen.model, 'swift')
  assert.deepEqual(seen.messages, [{ role: 'user', content: 'Ответь одним словом: готово.' }])
})