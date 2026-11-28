<script lang="ts">
  import { onMount } from 'svelte'
  import Icon from './Icon.svelte'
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

  function displayPath(path: string) {
    return path
      .replace(/^\\\\\?\\UNC\\/i, '\\\\')
      .replace(/^\\\\\?\\(?=[a-z]:\\)/i, '')
  }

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
  <section class="settings-card" aria-labelledby="notes-folder-title">
    <h2 id="notes-folder-title">Папка заметок</h2>
    <button type="button" class="folder-setting" disabled={busy || disabled} onclick={chooseFolder}>
      <Icon name="folder" size={18} />
      <span class="folder-label">
        <strong>Место хранения</strong>
        <span class="folder-path">{displayPath(notesRoot)}</span>
      </span>
      <Icon name="chevron" size={16} />
    </button>
    <p>При смене папки файлы остаются на прежнем месте.</p>
    {#if status}<p role="status">{status}</p>{/if}
  </section>
  <section class="settings-card" aria-labelledby="appearance-title">
    <h2 id="appearance-title">Оформление</h2>
    <button type="button" role="switch" aria-checked={dark} class="folder-setting theme-setting" disabled={disabled} onclick={onToggleTheme}>
      <Icon name={dark ? 'moon' : 'sun'} size={18} />
      <strong>Тёмная тема</strong>
      <span class="switch-track" class:enabled={dark} aria-hidden="true"></span>
    </button>
  </section>
</div>

<style>
  .settings-content { min-height: 0; overflow: auto; padding: 20px 24px; }
  .settings-card {
    width: min(100%, 680px); margin-inline: auto; display: grid; gap: 10px;
    border: 1px solid var(--border); border-radius: 8px; padding: 16px; background: var(--surface);
  }
  .settings-card + .settings-card { margin-top: 12px; }
  h2 { font-size: 17px; margin: 0 0 4px; }
  p { color: var(--muted); font-size: 13px; line-height: 1.45; margin: 0; }
  .folder-setting {
    display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 12px;
    padding: 11px 12px; border: 1px solid var(--border); border-radius: 7px;
    background: transparent; color: inherit; text-align: left; cursor: pointer;
  }
  .folder-setting:hover:not(:disabled) { background: color-mix(in srgb, currentColor 6%, transparent); }
  .folder-label { display: grid; gap: 3px; }
  .folder-path { color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .switch-track { width: 32px; height: 18px; border: 1px solid var(--border); border-radius: 10px; padding: 2px; }
  .switch-track::before { content: ''; display: block; width: 12px; height: 12px; border-radius: 50%; background: var(--muted); }
  .switch-track.enabled::before { margin-left: auto; background: currentColor; }
</style>
