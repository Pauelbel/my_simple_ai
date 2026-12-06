import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'

// The Windows wrapper sends the unlocked publisher key over stdin, never argv or a Git file.
const dir = new URL('../plugins/', import.meta.url)
const publicFile = new URL('catalog-publisher.pub', dir)
const rawPublic = key => Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url').toString('base64')
if (process.argv[2] === '--create-key') {
  const { privateKey } = generateKeyPairSync('ed25519')
  await writeFile(publicFile, rawPublic(privateKey) + '\n', { flag: 'wx' })
  process.stdout.write(privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64'))
} else {
  const chunks = []
  for await (const chunk of process.stdin) chunks.push(chunk)
  const key = createPrivateKey({ key: Buffer.from(Buffer.concat(chunks).toString().trim(), 'base64'), format: 'der', type: 'pkcs8' })
  if (rawPublic(key) !== (await readFile(publicFile, 'utf8')).trim()) throw Error('Ключ не соответствует закреплённому ключу издателя.')
  const listings = JSON.parse(await readFile(new URL('listings.json', dir)))
  const plugins = []
  for (const [id, [label, description]] of Object.entries(listings)) {
    const bytes = await readFile(new URL(id + '/package.json', dir))
    const pkg = JSON.parse(bytes)
    if (pkg.id !== id || pkg.apiVersion !== 2 || !/^\d+\.\d+\.\d+$/.test(pkg.version)) throw Error('Неверный пакет ' + id)
    plugins.push({ id, label, description, version: pkg.version, sha256: createHash('sha256').update(bytes).digest('hex') })
  }
  const payload = Buffer.from(JSON.stringify({ schemaVersion: 3, plugins }))
  const signature = sign(null, Buffer.concat([Buffer.from('my-simple-ai:plugin-catalog:v3\0'), payload]), key)
  await writeFile(new URL('catalog-workspaces.signed.json', dir), JSON.stringify({ payload: payload.toString('base64'), signature: signature.toString('base64') }) + '\n')
}
