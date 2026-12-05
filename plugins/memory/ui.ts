import { mount } from 'svelte'
import { start } from '../plugin-ui'
import { MemoryPlugin } from './index'
import MemorySettings from './MemorySettings.svelte'

start('memory', ({ init, target, request, save, serve }) => {
  let current = init.stored
  const plugin = new MemoryPlugin({
    getItem: () => current,
    setItem: async (_key, value) => { await save(value); current = value },
    removeItem: () => { throw Error('Удаление данных требует подтверждения в приложении.') },
  })
  plugin.setEnabled(true)
  window.addEventListener('pagehide', () => plugin.setEnabled(false), {once:true})
  serve(async (action, prompt) => {
    const endpoint = init.modelEnabled ? init.modelProfile?.server : ''
    if (action === 'context') return plugin.context(endpoint, prompt)
    return plugin.extract(endpoint, prompt, ({ instruction, userData }) =>
      request<string>('model-reply', {messages:[{role:'system', content:instruction}, {role:'user', content:userData}]}))
  })
  mount(MemorySettings, {target, props: {plugin}})
})
