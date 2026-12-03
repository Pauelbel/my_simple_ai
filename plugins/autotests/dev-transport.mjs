import { spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { isAbsolute, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const runner = fileURLToPath(new URL('./runner.py', import.meta.url))
const endpoint = '/__msa-dev/autotests'

function runDemo() {
  const local = process.env.LOCALAPPDATA
  const runtime = process.env.MSA_QA_PYTHON ??
    (local ? join(local, 'ai.mysimple.desktop.local-dev', 'qa', 'runtime', 'Scripts', 'python.exe') : '')
  if (!isAbsolute(runtime) || !existsSync(runtime)) {
    return Promise.resolve({ ok: false, tests: [], message: 'Python для автотестов не найден. Укажи полный путь к своему Python в MSA_QA_PYTHON. Блокноту Python не нужен.' })
  }
  return new Promise(resolve => {
    const child = spawn(runtime, [runner, 'check-demo'], {
      shell: false, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, PYTHONUTF8: '1' },
    })
    let stdout = '', failed = false
    const timeout = setTimeout(() => { failed = true; child.kill() }, 90_000)
    child.stdout.on('data', chunk => {
      stdout += chunk.toString('utf8')
      if (stdout.length > 64 * 1024) { failed = true; child.kill() }
    })
    child.stderr.resume()
    child.once('error', () => {
      clearTimeout(timeout)
      resolve({ ok: false, tests: [], message: 'Не удалось запустить Python для проверки.' })
    })
    child.once('close', () => {
      clearTimeout(timeout)
      if (!failed) try {
        const result = JSON.parse(stdout)
        if (typeof result?.ok === 'boolean' && Array.isArray(result.tests) && typeof result.message === 'string') return resolve(result)
      } catch { /* Return a friendly failure instead of raw logs. */ }
      resolve({ ok: false, tests: [], message: 'Демо не завершилось. Проверь зависимости Python и установленный Edge.' })
    })
  })
}

export function autotestsDevTransport() {
  let pending = false
  return {
    name: 'autotests-dev-transport',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        if (request.url !== endpoint) return next()
        function json(status, data) {
          response.writeHead(status, { 'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store' })
          response.end(JSON.stringify(data))
        }
        const host = request.headers.host ?? ''
        if (request.method !== 'POST' || !/^127\.0\.0\.1:\d+$/.test(host) ||
          request.headers.origin !== 'http://' + host || request.headers['x-msa-dev'] !== 'autotests' ||
          request.headers['transfer-encoding'] || Number(request.headers['content-length'] ?? 0) !== 0) {
          return json(403, { ok: false, tests: [], message: 'Запусти проверку из локального окна разработки.' })
        }
        if (pending) return json(409, { ok: false, tests: [], message: 'Проверка уже выполняется.' })
        pending = true
        void runDemo().then(data => json(200, data)).catch(() =>
          json(500, { ok: false, tests: [], message: 'Не удалось выполнить проверку.' }))
          .finally(() => { pending = false })
      })
    },
  }
}