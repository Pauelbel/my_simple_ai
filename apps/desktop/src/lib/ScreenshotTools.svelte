<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import Icon from './Icon.svelte'

  let { active }: { active: boolean } = $props()
  let busy = $state(false)
  let error = $state('')
  let selectingVideo = $state(false)

  async function record() {
    selectingVideo = true
    error = ''
    try {
      await invoke('record_screen_video')
    } catch (reason) {
      error = String(reason)
    } finally {
      selectingVideo = false
    }
  }

  async function capture() {
    busy = true
    error = ''
    try {
      await invoke('capture_screenshot')
    } catch (reason) {
      error = String(reason)
    } finally {
      busy = false
    }
  }

  async function openFolder(command: 'open_screenshots_folder' | 'open_videos_folder') {
    error = ''
    try {
      await invoke(command)
    } catch (reason) {
      error = String(reason)
    }
  }
</script>

<section class="tools" hidden={!active} aria-label="Инструменты">
  <div class="tool-cards">
    <article class="tool-card" aria-labelledby="screenshots-title">
      <h2 id="screenshots-title"><Icon name="screenshot" size={15} /> Скриншоты</h2>
      <div class="screenshot-actions">
        <button type="button" class="button primary" disabled={busy || selectingVideo} onclick={capture}>Сделать скриншот</button>
        <button type="button" class="button" onclick={() => openFolder('open_screenshots_folder')} aria-label="Открыть папку со скриншотами">Открыть папку</button>
      </div>
    </article>
    <article class="tool-card" aria-labelledby="video-title">
      <h2 id="video-title"><Icon name="video" size={15} /> Запись видео</h2>
      <div class="screenshot-actions">
        <button type="button" class="button primary" disabled={selectingVideo || busy} onclick={record}>Записать область</button>
        <button type="button" class="button" onclick={() => openFolder('open_videos_folder')} aria-label="Открыть папку с видео">Открыть папку</button>
      </div>
    </article>
  </div>
  {#if error}<p class="error" role="status">{error}</p>{/if}
</section>

<style>
  .tools { padding: 14px; min-height: 0; overflow: auto; }
  .tool-cards { display: grid; grid-template-columns: repeat(auto-fill, min(228px, 100%)); gap: 8px; align-items: start; }
  .tool-card { padding: 8px; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); }
  .tool-card h2 { display: flex; align-items: center; gap: 6px; margin: 0 0 6px; font-size: 13px; font-weight: 600; }
  .screenshot-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 5px; }
  .screenshot-actions .button { padding-inline: 4px; }
  .error { margin: 10px 0 0; color: var(--danger); }
</style>
