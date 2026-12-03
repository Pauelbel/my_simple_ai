import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { modelsDevTransport } from '../plugins/models/dev-transport.mjs'

export default defineConfig({
  plugins: [svelte(), modelsDevTransport()],
  resolve: { dedupe: ['svelte'] },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1421,
    strictPort: true,
    fs: { allow: ['.', '../plugins/catalog.json', '../plugins/models'] },
    watch: { ignored: ['**/src-tauri/target/**'] },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
})
