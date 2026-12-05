<script lang="ts">
  import type { PluginUI } from '../plugin-ui'
  import ModelSettings from './ModelSettings.svelte'

  let { ui }: { ui: PluginUI } = $props()
  function readProfile() {
    if (ui.init.stored === null) return { server: '', model: '' }
    const saved = JSON.parse(ui.init.stored)
    if (typeof saved?.server !== 'string' || typeof saved?.model !== 'string') throw Error('Invalid model profile')
    return { server: saved.server as string, model: saved.model as string }
  }
  let profile = $state(readProfile())
  function change(next: typeof profile) {
    profile = next
    void ui.save(JSON.stringify(next)).catch(() => { /* Shared save error stays visible. */ })
  }
</script>
<ModelSettings {profile} onChange={change}
  discover={server => ui.request('model-list', {server})}
  probe={(server, model) => ui.request('model-probe', {server, model})} />
