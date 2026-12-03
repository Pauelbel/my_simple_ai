import { createHash } from 'node:crypto'
import { readFile } from 'node:fs/promises'

const prefix = '/__msa-dev/plugin-packages/'

export function pluginPackagesDevTransport() {
  return {
    name: 'plugin-packages-dev-transport',
    apply: 'serve',
    async configureServer(server) {
      const bytes = await readFile(new URL('./plugin.json', import.meta.url))
      const { version } = JSON.parse(bytes.toString('utf8'))
      const sha256 = createHash('sha256').update(bytes).digest('hex')
      const catalog = JSON.stringify({ schemaVersion: 2, plugins: [{ id: 'models', version, sha256 }] })
      server.middlewares.use((request, response, next) => {
        if (!request.url?.startsWith(prefix)) return next()
        if (request.method !== 'GET' || !/^127\.0\.0\.1:\d+$/.test(request.headers.host ?? '')) {
          response.writeHead(403).end()
          return
        }
        const body = request.url === prefix + 'catalog.json' ? catalog :
          request.url === prefix + 'models/' + version + '.json' ? bytes : null
        if (!body) {
          response.writeHead(404).end()
          return
        }
        response.writeHead(200, {
          'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store',
          'x-content-type-options': 'nosniff',
        }).end(body)
      })
    },
  }
}
