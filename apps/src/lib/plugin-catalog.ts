import bundled from '../../plugins/catalog.json?raw'
import { decodePluginCatalog, maxCatalogSize } from './module-settings'

export const bundledCatalog = decodePluginCatalog(bundled)
export const pluginCatalogUrl = 'https://raw.githubusercontent.com/Pauelbel/my_simple_ai/refs/heads/master/apps/plugins/catalog.json'

export async function fetchPluginCatalog() {
  const response = await fetch(pluginCatalogUrl, {
    cache: 'no-cache', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(6000),
  })
  if (!response.ok || !response.body) throw new Error('Каталог GitHub недоступен.')
  const reader = response.body.getReader()
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let source = ''
  let bytes = 0
  try {
    for (;;) {
      const { value, done } = await reader.read()
      if (done) break
      bytes += value.byteLength
      if (bytes > maxCatalogSize) throw new Error('Каталог больше 64 КБ.')
      source += decoder.decode(value, { stream: true })
    }
    source += decoder.decode()
    return decodePluginCatalog(source)
  } finally {
    await reader.cancel().catch(() => undefined)
  }
}