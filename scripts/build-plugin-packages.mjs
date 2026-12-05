// Build one official, offline-capable UI per package. Run from any working directory.
import { createRequire } from 'node:module'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { readFile, writeFile } from 'node:fs/promises'

const apps = new URL('../apps/', import.meta.url)
const require = createRequire(new URL('package.json', apps))
const { build } = await import(pathToFileURL(require.resolve('vite')).href)
const { svelte } = await import(pathToFileURL(require.resolve('@sveltejs/vite-plugin-svelte')).href)
const versions = { models: '1.0.0', chat: '1.0.0', memory: '1.0.0', autotests: '1.0.0' }
const ids = Object.keys(versions)
const qaFiles = ['runner.py', 'qa_suite.py', 'auth_run.py', 'demo_recorder.py', 'report_export.py', 'requirements.txt']
const args = process.argv.slice(2)
const check = args.includes('--check')
const selected = args.filter(arg => arg !== '--check')
if (selected.some(id => !ids.includes(id))) throw Error('Expected plugin ID: ' + ids.join(', '))

for (const id of selected.length ? selected : ids) {
  const folder = new URL('../plugins/' + id + '/', import.meta.url)
  const bundle = await build({
    root: fileURLToPath(apps),
    configFile: false,
    envFile: false,
    logLevel: 'warn',
    plugins: [svelte({compilerOptions: {
      cssHash: ({ name, css, hash }) => 'svelte-' + hash(name + '\n' + css.replace(/\r\n/g, '\n')),
    }})],
    resolve: { dedupe: ['svelte'] },
    build: {
      target: 'es2022', write: false, copyPublicDir: false,
      lib: { entry: fileURLToPath(new URL('ui.ts', folder)), name: 'PluginUI', formats: ['iife'], fileName: 'plugin' },
    },
  })
  const files = {}
  if (id === 'autotests') {
    for (const name of qaFiles) files[name] = (await readFile(new URL(name, folder), 'utf8')).replace(/\r\n/g, '\n')
  }
  const output = (Array.isArray(bundle) ? bundle[0] : bundle).output
  const script = output.find(asset => asset.type === 'chunk' && asset.isEntry)
  const css = output.find(asset => asset.type === 'asset' && asset.fileName.endsWith('.css'))
  if (!script || !css || output.length !== 2) throw Error('Expected one script and stylesheet for ' + id)
  const data = JSON.stringify({apiVersion:1, id, version:versions[id], script:script.code, style:css.source, files}) + '\n'
  const path = new URL('package.json', folder)
  if (check) {
    if (await readFile(path, 'utf8') !== data) throw Error('Rebuild stale package: ' + id)
  } else {
    await writeFile(path, data)
  }
  console.log(id, Buffer.byteLength(data), 'bytes')
}
