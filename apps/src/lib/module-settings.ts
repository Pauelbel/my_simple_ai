export type ModulePackage = {
  schemaVersion: 1
  id: string
  label: string
  description: string
  setting: { label: string; default: boolean }
}

export type PluginInterface = {
  target: 'settings' | 'workspace'
  iconPath: string
  provides: string[]
  uses: string[]
  worker?: string
}
export type InstalledModule = { sidebar?: PluginInterface; manifest: ModulePackage; installed: boolean; value: boolean; version?: string }

export const moduleRegistryKey = 'my-simple-ai.module-registry.v1'
export const maxModuleSize = 32768
const maxEntries = 24

function matchesShape(value: unknown, keys: string[]): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false
  return Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key))
}

function plainLabel(value: unknown, max: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= max
    && !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(value)
}

function validateModule(data: unknown): ModulePackage {
  if (!matchesShape(data, ['schemaVersion', 'id', 'label', 'description', 'setting'])) {
    throw new Error('В описании модуля не хватает полей или есть лишние.')
  }
  if (data.schemaVersion !== 1) throw new Error('Эта версия описания модуля не поддерживается.')
  if (typeof data.id !== 'string' || !/^[a-z][a-z0-9-]{0,39}$/.test(data.id) || coreTabIds.has(data.id)) {
    throw new Error('У модуля недопустимый идентификатор.')
  }
  if (!plainLabel(data.label, 48) || !plainLabel(data.description, 240) ||
    !matchesShape(data.setting, ['label', 'default']) || !plainLabel(data.setting.label, 72) ||
    typeof data.setting.default !== 'boolean') {
    throw new Error('Проверьте название, описание и настройку модуля.')
  }
  return {
    schemaVersion: 1, id: data.id, label: data.label, description: data.description,
    setting: { label: data.setting.label, default: data.setting.default },
  }
}

export function decodeModule(source: string): ModulePackage {
  if (source.length > maxModuleSize) throw new Error('Описание модуля больше 32 КБ.')
  let parsed: unknown
  try { parsed = JSON.parse(source.replace(/^\uFEFF/, '')) } catch {
    throw new Error('Файл не является корректным JSON.')
  }
  return validateModule(parsed)
}

export function readModuleRegistry(source: string | null): InstalledModule[] {
  if (source === null) return []
  const parsed: unknown = JSON.parse(source)
  if (!Array.isArray(parsed) || parsed.length > maxEntries) throw new Error('Неверный список модулей.')
  const found = new Set<string>()
  return parsed.map(value => {
    const legacy = matchesShape(value, ['manifest', 'installed', 'value'])
    const current = matchesShape(value, ['manifest', 'installed', 'value', 'version']) && isVersion(value.version)
    if ((!legacy && !current) ||
      typeof value.installed !== 'boolean' || typeof value.value !== 'boolean') {
      throw new Error('Неверная запись модуля.')
    }
    const manifest = validateModule(value.manifest)
    if (found.has(manifest.id)) throw new Error('Дублирующийся модуль в списке.')
    found.add(manifest.id)
    return { manifest, installed: value.installed, value: value.value, ...(current ? { version: value.version as string } : {}) }
  })
}

export function registrableModule(registry: readonly InstalledModule[], manifest: ModulePackage): InstalledModule[] {
  const prior = registry.find(entry => entry.manifest.id === manifest.id)
  if (prior?.installed) throw new Error('Этот модуль уже подключён.')
  if (!prior && registry.length >= maxEntries) throw new Error('Достигнут предел списка модулей.')
  const next = { manifest, installed: true, value: prior?.value ?? manifest.setting.default, ...(prior?.version ? { version: prior.version } : {}) }
  return prior ? registry.map(entry => entry === prior ? next : entry) : [...registry, next]
}

export function buildSettingsTabs(registry: readonly InstalledModule[]) {
  return [
    ...coreTabs,
    ...registry.filter(entry => entry.installed).map(({ manifest }) => ({ id: manifest.id, label: manifest.label })),
  ]
}

const coreTabs = [
  { id: 'general', label: 'Общие' },
  { id: 'notes', label: 'Заметки' },
  { id: 'plugins', label: 'Плагины' },
]
const coreTabIds = new Set(coreTabs.map(tab => tab.id))
export type CatalogPlugin = { version: string; manifest: ModulePackage }
export const maxCatalogSize = 64 * 1024

function isVersion(value: unknown): value is string {
  return typeof value === 'string' && /^(0|[1-9]\d{0,3})(\.(0|[1-9]\d{0,3})){2}$/.test(value)
}

function newer(version: string, previous: string | undefined) {
  if (!previous) return true
  const a = version.split('.').map(Number)
  const b = previous.split('.').map(Number)
  const diff = a.map((n, i) => n - b[i]).find(n => n !== 0)
  return (diff ?? 0) > 0
}

export function decodePluginCatalog(source: string): CatalogPlugin[] {
  if (source.length > maxCatalogSize) throw new Error('Каталог слишком большой.')
  const data: unknown = JSON.parse(source.replace(/^\uFEFF/, ''))
  if (!matchesShape(data, ['schemaVersion', 'plugins']) || data.schemaVersion !== 1 ||
    !Array.isArray(data.plugins) || data.plugins.length > maxEntries) {
    throw new Error('Каталог плагинов не поддерживается.')
  }
  const ids = new Set<string>()
  return data.plugins.map((entry: unknown) => {
    if (!matchesShape(entry, ['version', 'manifest']) || !isVersion(entry.version)) throw new Error('Неверная версия плагина.')
    const manifest = validateModule(entry.manifest)
    if (ids.has(manifest.id)) throw new Error('Плагин повторяется в каталоге.')
    ids.add(manifest.id)
    return { version: entry.version, manifest }
  })
}

export function pluginUpdates(registry: readonly InstalledModule[], catalog: readonly CatalogPlugin[]) {
  return catalog.filter(plugin => registry.some(entry => entry.installed && entry.manifest.id === plugin.manifest.id && newer(plugin.version, entry.version)))
}

export function applyCatalogPlugin(registry: readonly InstalledModule[], plugin: CatalogPlugin): InstalledModule[] {
  const prior = registry.find(entry => entry.manifest.id === plugin.manifest.id)
  if (prior?.version && prior.version !== plugin.version && !newer(plugin.version, prior.version)) throw new Error('Нельзя заменить плагин более старой версией.')
  if (prior?.installed && !newer(plugin.version, prior.version)) throw new Error('Эта версия уже подключена.')
  if (!prior && registry.length >= maxEntries) throw new Error('Достигнут предел списка плагинов.')
  const next = { ...plugin, installed: true, value: prior?.value ?? plugin.manifest.setting.default }
  return prior ? registry.map(entry => entry === prior ? next : entry) : [...registry, next]
}