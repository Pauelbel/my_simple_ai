const repo = 'https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/tags/'
const reserved = new Set(['general', 'notes', 'plugins'])
const supported = Object.freeze({ models: ['models.local'], chat: ['chat.history', 'chat.skills'], memory: ['memory.local'], autotests: ['tests.local'] })
const maxBytes = 64 * 1024

function exactly(value, keys) {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key))
}

function plain(value, length) {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= length &&
    !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(value)
}

export function pluginPackageUrl(entry) {
  if (!exactly(entry, ['id', 'version', 'sha256']) ||
    typeof entry.id !== 'string' || reserved.has(entry.id) || !/^[a-z][a-z0-9-]{0,39}$/.test(entry.id) ||
    !Object.hasOwn(supported, entry.id) || typeof entry.version !== 'string' ||
    !/^(0|[1-9]\d{0,3})(\.(0|[1-9]\d{0,3})){2}$/.test(entry.version) ||
    typeof entry.sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(entry.sha256)) {
    throw new Error('В каталоге указан недопустимый идентификатор или версия пакета.')
  }
  return repo + 'plugin-' + entry.id + '-v' + entry.version + '/plugins/' + entry.id + '/plugin.json'
}

function validate(data, entry) {
  if (!exactly(data, ['apiVersion', 'id', 'version', 'settingsTab', 'capabilities'])) throw new Error('В пакете недопустимые поля.')
  if (data.apiVersion !== 1) throw new Error('Версия интерфейса плагинов не поддерживается.')
  if (data.id !== entry.id || data.version !== entry.version) throw new Error('Неверный идентификатор или версия плагина.')
  if (!exactly(data.settingsTab, ['label', 'description']) ||
    !plain(data.settingsTab.label, 48) || !plain(data.settingsTab.description, 240)) {
    throw new Error('Не задано понятное описание вкладки плагина.')
  }
  const permissions = supported[entry.id]
  if (!Array.isArray(data.capabilities) || data.capabilities.length !== permissions.length ||
    !permissions.every(permission => data.capabilities.includes(permission))) {
    throw new Error('Пакет запрашивает неподдерживаемые разрешения.')
  }
  return data
}

export async function loadPluginPackage(entry, fetchPackage = fetch) {
  const response = await fetchPackage(pluginPackageUrl(entry), {
    credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000),
  })
  if (!response.ok || !response.body) throw new Error('Не удалось скачать пакет плагина.')
  const reader = response.body.getReader()
  const chunks = []
  let length = 0
  try {
    for (;;) {
      const { value, done } = await reader.read()
      if (done) break
      length += value.byteLength
      if (length > maxBytes) throw new Error('Пакет плагина слишком большой.')
      chunks.push(value)
    }
  } finally { await reader.cancel().catch(() => undefined) }
  const bytes = new Uint8Array(length)
  let offset = 0
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength }
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  const hex = Array.from(digest, byte => byte.toString(16).padStart(2, '0')).join('')
  if (hex !== entry.sha256) throw new Error('Не удалось проверить целостность пакета.')
  let parsed
  try { parsed = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)) }
  catch { throw new Error('Пакет не содержит корректный JSON.') }
  return validate(parsed, entry)
}