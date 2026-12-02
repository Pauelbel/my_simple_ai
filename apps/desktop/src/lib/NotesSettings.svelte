<script lang="ts">
  import { onMount } from 'svelte'
  import Icon from './Icon.svelte'
  import StorageSettingsCard from './StorageSettingsCard.svelte'
  import { getNotesRoot, pickNotesRoot } from './bridge'

  let { onChange, dark, onToggleTheme, disabled, busy = $bindable(false) }: {
    onChange: (path: string) => Promise<void>
    dark: boolean
    onToggleTheme: () => void
    disabled: boolean
    busy: boolean
  } = $props()

  let notesRoot = $state('')
  let status = $state('')

  onMount(async () => {
    try {
      notesRoot = await getNotesRoot()
    } catch (error) {
      status = String(error)
    }
  })

  async function chooseFolder() {
    if (disabled || busy) return
    busy = true
    status = ''
    try {
      const path = await pickNotesRoot()
      if (!path || path === notesRoot) return
      await onChange(path)
      notesRoot = path
    } catch (error) {
      status = String(error)
    } finally {
      busy = false
    }
  }
</script>

<div class="settings-content">
  <StorageSettingsCard title="Папка заметок" path={notesRoot} disabled={busy || disabled} {status} onChoose={chooseFolder} />
  <section class="settings-card appearance-card" aria-labelledby="appearance-title">
    <h2 id="appearance-title">Оформление</h2>
    <button type="button" role="switch" aria-checked={dark} class="folder-setting theme-setting" disabled={disabled} onclick={onToggleTheme}>
      <Icon name={dark ? 'moon' : 'sun'} size={18} />
      <strong>Тёмная тема</strong>
      <span class="switch-track" class:enabled={dark} aria-hidden="true"></span>
    </button>
  </section>
</div>

<style>
  .appearance-card { margin-top: 12px; }
  h2 { font-size: 17px; margin: 0 0 4px; }
  .switch-track { width: 32px; height: 18px; border: 1px solid var(--border); border-radius: 10px; padding: 2px; }
  .switch-track::before { content: ''; display: block; width: 12px; height: 12px; border-radius: 50%; background: var(--muted); }
  .switch-track.enabled::before { margin-left: auto; background: var(--accent); }
</style>
