import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { modelsDevTransport } from '../plugins/models/dev-transport.mjs'
import { autotestsDevTransport } from '../plugins/autotests/dev-transport.mjs'

export default defineConfig({
  plugins: [svelte(), modelsDevTransport(), autotestsDevTransport()],
  resolve: { dedupe: ['svelte'] },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1421,
    strictPort: true,
    fs: { allow: ['.', '../plugins/catalog.json', '../plugins/models', '../plugins/chat', '../plugins/memory', '../plugins/autotests/AutotestsPreview.svelte'] },
    watch: { ignored: ['**/src-tauri/target/**'] },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
})
