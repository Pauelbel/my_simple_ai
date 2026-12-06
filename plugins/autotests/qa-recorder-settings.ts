import { preferences } from './workspace-bridge'
const legacyKey = 'qa.recorder.v1'
const timeoutKey = 'qa.recorder-timeouts.v1'
export const recorderDefaults = { navigation: 20, action: 30 }

export function validRecorderTimeout(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 120
}

function read(key: string) {
  try { return JSON.parse(preferences.getItem(key) ?? 'null') }
  catch { return null }
}

export function readRecorderTimeouts() {
  const values = read(timeoutKey) ?? read(legacyKey)
  return {
    navigation: validRecorderTimeout(values?.navigation) ? values.navigation as number : recorderDefaults.navigation,
    action: validRecorderTimeout(values?.action) ? values.action as number : recorderDefaults.action,
  }
}

export function saveRecorderTimeouts(navigation: number, action: number) {
  preferences.setItem(timeoutKey, JSON.stringify({ navigation, action }))
}

function projectAddressKey(projectId: string) { return 'qa.start-url.v1.' + projectId }

function safeAddress(value: unknown) {
  if (typeof value !== 'string' || !value.trim()) return ''
  try {
    const input = value.trim()
    const url = new URL(input.includes('://') ? input : 'https://' + input)
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) return ''
    return url.origin + url.pathname // Do not store query strings or fragments that may include secrets.
  } catch { return '' }
}

export function readProjectStartUrl(projectId: string) {
  return safeAddress(read(projectAddressKey(projectId)))
    || (projectId === 'default' ? safeAddress(read(legacyKey)?.url) || '' : '')
}

export function rememberProjectStartUrl(projectId: string, value: string) {
  const address = safeAddress(value)
  if (address) {
    try { preferences.setItem(projectAddressKey(projectId), JSON.stringify(address)) }
    catch { /* The current recording can continue without persisted preferences. */ }
  }
}
