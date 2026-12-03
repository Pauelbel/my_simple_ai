import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1421,
    strictPort: true,
    fs: { allow: ['.', '../plugins/catalog.json'] },
    watch: { ignored: ['**/src-tauri/target/**'] },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
})
