import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { test } from 'node:test'
const read = (file) => readFile(new URL('../apps/' + file, import.meta.url), 'utf8')

test('desktop shell has no optional native commands, entrypoints or bundled resources', async () => {
  const native = await read('src-tauri/src/lib.rs')
  assert.doesNotMatch(native, /release_qa_|release_worker_|qa_workspace|chat::|browser::|screenshots::|video::|skills::|save_app_data/)
  const windows = JSON.parse(await read('src-tauri/tauri.windows.conf.json'))
  assert.deepEqual(Object.keys(windows.bundle.resources ?? {}), [])
  assert.doesNotMatch(await read('src/main.ts'), /RecordingControls|ScreenshotSelection/)
})

test('the base settings menu has only core contributions', async () => {
  const { buildSettingsTabs } = await import('../apps/src/lib/module-settings.ts')
  assert.deepEqual(buildSettingsTabs([]).map(x => x.id), ['general', 'notes', 'plugins'])
})
