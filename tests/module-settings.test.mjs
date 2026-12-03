import assert from 'node:assert/strict'
import { test } from 'node:test'
import { buildSettingsTabs, decodeModule, registrableModule, readModuleRegistry, decodePluginCatalog, pluginUpdates, applyCatalogPlugin } from '../apps/src/lib/module-settings.ts'

const raw = { schemaVersion: 1, id: 'demo', label: 'Демо', description: 'Пробный пакет', setting: { label: 'Показывать подсказку', default: true } }
test('settings-only packages have a closed schema and cannot install actions or reserve core tabs', () => {
  const pkg = decodeModule(JSON.stringify(raw))
  assert.equal(pkg.id, 'demo')
  assert.throws(() => decodeModule(JSON.stringify({ ...raw, script: 'ignored' })))
  assert.throws(() => decodeModule(JSON.stringify({ ...raw, id: '../anywhere' })))
  assert.throws(() => decodeModule(JSON.stringify({ ...raw, id: 'general' })))
  assert.throws(() => decodeModule(JSON.stringify({ ...raw, schemaVersion: 2 })))
  assert.throws(() => decodeModule(' '.repeat(32769)))
})
test('uninstall hides a settings tab, reinstall preserves the module preference', () => {
  const installed = registrableModule([], decodeModule(JSON.stringify(raw)))
  assert.deepEqual(buildSettingsTabs(installed).map(x => x.id), ['general', 'notes', 'plugins', 'demo'])
  const disabled = installed.map(entry => ({ ...entry, installed: false, value: false }))
  assert.deepEqual(buildSettingsTabs(disabled).map(x => x.id), ['general', 'notes', 'plugins'])
  const restored = registrableModule(readModuleRegistry(JSON.stringify(disabled)), decodeModule(JSON.stringify(raw)))
  assert.equal(restored[0].value, false)
  assert.deepEqual(buildSettingsTabs(restored).map(x => x.id), ['general', 'notes', 'plugins', 'demo'])
})

test('catalog rejects invalid versions, duplicate IDs and executable fields', () => {
  const item = { version: '1.0.0', manifest: raw }
  const parse = plugins => decodePluginCatalog(JSON.stringify({ schemaVersion: 1, plugins }))
  assert.deepEqual(parse([item]), [item])
  assert.throws(() => parse([item, item]))
  assert.throws(() => parse([{ ...item, version: '1.0.x' }]))
  for (const id of ['notes', 'plugins']) assert.throws(() => parse([{ ...item, manifest: { ...raw, id } }]))
  assert.throws(() => parse([{ ...item, manifest: { ...raw, executable: 'test.js' } }]))
})
test('new versions update installed plugins only and preserve preferences', () => {
  const one = { version: '1.9.0', manifest: raw }
  const two = { version: '1.10.0', manifest: { ...raw, label: 'Демо 2' } }
  const installed = applyCatalogPlugin([], one).map(entry => ({ ...entry, value: false }))
  assert.equal(pluginUpdates(installed, [two]).length, 1)
  assert.equal(pluginUpdates(installed.map(entry => ({ ...entry, installed: false })), [two]).length, 0)
  assert.deepEqual(readModuleRegistry(JSON.stringify(installed)), installed)
  const updated = applyCatalogPlugin(installed, two)
  assert.equal(updated[0].value, false)
  assert.equal(updated[0].manifest.label, 'Демо 2')
  assert.throws(() => applyCatalogPlugin(updated, one))
  assert.equal(pluginUpdates(updated, [two]).length, 0)
})