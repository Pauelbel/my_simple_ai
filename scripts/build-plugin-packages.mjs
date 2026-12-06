// Build one official, offline-capable UI per package. Run from any working directory.
import { createRequire } from 'node:module'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { readFile, writeFile } from 'node:fs/promises'

const apps = new URL('../apps/', import.meta.url)
const require = createRequire(new URL('package.json', apps))
const { build } = await import(pathToFileURL(require.resolve('vite')).href)
const { svelte } = await import(pathToFileURL(require.resolve('@sveltejs/vite-plugin-svelte')).href)
const ids = Object.keys(JSON.parse(await readFile(new URL('../plugins/listings.json', import.meta.url), 'utf8')))

const args = process.argv.slice(2)
const check = args.includes('--check')
const selected = args.filter(arg => arg !== '--check')
if (selected.some(id => !ids.includes(id))) throw Error('Expected plugin ID: ' + ids.join(', '))

for (const id of selected.length ? selected : ids) {
  const folder = new URL('../plugins/' + id + '/', import.meta.url)
  const { version, files: resources = [], ...sidebar } = JSON.parse(await readFile(new URL('sidebar.json', folder), 'utf8'))
  const bundle = await build({
    root: fileURLToPath(apps),
    configFile: false,
    envFile: false,
    logLevel: 'warn',
    plugins: [svelte({compilerOptions: {
      cssHash: ({ name, css, hash }) => 'svelte-' + hash(name + '\n' + css.replace(/\r\n/g, '\n')),
    }})],
    resolve: { dedupe: ['svelte', '@codemirror/view', '@codemirror/state', '@codemirror/commands', '@codemirror/lang-python', '@codemirror/language', '@lezer/highlight', 'remark-gfm', 'remark-parse', 'unified'] },
    build: {
      target: 'es2022', write: false, copyPublicDir: false,
      lib: { entry: fileURLToPath(new URL('ui.ts', folder)), name: 'PluginUI', formats: ['iife'], fileName: 'plugin' },
    },
  })
  const files = {}
  for (const name of resources) {
    if (!/^[a-z][a-z0-9_]*\.(py|js|txt|html)$/.test(name)) throw Error('Invalid resource ' + name)
    files[name] = (await readFile(new URL(name, folder), 'utf8')).replace(/\r\n/g, '\n')
  }
  const output = (Array.isArray(bundle) ? bundle[0] : bundle).output
  const script = output.find(asset => asset.type === 'chunk' && asset.isEntry)
  const css = output.find(asset => asset.type === 'asset' && asset.fileName.endsWith('.css'))
  if (!script || !css || output.length !== 2) throw Error('Expected one script and stylesheet for ' + id)
  const data = JSON.stringify({apiVersion:2, id, version, sidebar, script:script.code, style:css.source, files}) + '\n'
  const path = new URL('package.json', folder)
  if (check) {
    if (await readFile(path, 'utf8') !== data) throw Error('Rebuild stale package: ' + id)
  } else {
    await writeFile(path, data)
  }
  console.log(id, Buffer.byteLength(data), 'bytes')
}
