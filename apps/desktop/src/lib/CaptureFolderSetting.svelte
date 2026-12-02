<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import StorageSettingsCard from './StorageSettingsCard.svelte'

  let { kind, disabled }: { kind: 'screenshots' | 'videos'; disabled: boolean } = $props()
  let path = $state('')
  let busy = $state(true)
  let error = $state('')

  onMount(() => {
    void invoke<string>(`${kind}_folder`)
      .then(value => { path = value })
      .catch(reason => { error = String(reason) })
      .finally(() => { busy = false })
  })

  async function choose() {
    busy = true
    error = ''
    try {
      path = await invoke<string | null>(`choose_${kind}_folder`) ?? path
    } catch (reason) {
      error = String(reason)
    } finally {
      busy = false
    }
  }
</script>

<StorageSettingsCard title={kind === 'videos' ? 'Папка видеозаписей' : 'Папка скриншотов'}
  {path} disabled={busy || disabled} status={error} onChoose={choose} />
