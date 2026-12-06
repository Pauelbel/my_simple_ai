import type { PluginUI } from '../plugin-ui'

let ui: PluginUI
let values: Record<string, string> = {}
export let modelProfile = { server: '', model: '' }

export function connect(plugin: PluginUI) {
  ui = plugin
  if (ui.init.stored) {
    const stored = JSON.parse(ui.init.stored)
    if (!stored || typeof stored !== 'object' || Array.isArray(stored)) throw Error('Проверьте настройки записи.')
    values = stored
  }
  if (ui.init.modelEnabled) modelProfile = ui.init.modelProfile
}

export const preferences = {
  getItem(key: string) { return values[key] ?? null },
  setItem(key: string, value: string) {
    if (values[key] === value) return
    values[key] = value
    void ui.save(JSON.stringify(values)).catch(() => { /* The host displays the storage error. */ })
  },
}

export function invoke<T>(action: string, data: Record<string, unknown> = {}) {
  return ui.request<T>(action, data)
}

export async function confirmAction(message: string) {
  const dialog = document.createElement('dialog')
  const text = document.createElement('p')
  text.textContent = message
  const cancel = document.createElement('button')
  cancel.className = 'button'
  cancel.textContent = 'Отмена'
  cancel.onclick = () => dialog.close()
  const accept = document.createElement('button')
  accept.className = 'button primary'
  accept.textContent = 'Продолжить'
  accept.onclick = () => dialog.close('ok')
  dialog.append(text, cancel, accept)
  document.body.append(dialog)
  return new Promise<boolean>(resolve => {
    dialog.onclose = () => { dialog.remove(); resolve(dialog.returnValue === 'ok') }
    dialog.showModal()
  })
}
