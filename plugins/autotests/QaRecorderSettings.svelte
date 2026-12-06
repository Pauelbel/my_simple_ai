<script lang="ts">
  import FieldFrame from '../../apps/src/lib/FieldFrame.svelte'
  import { readRecorderTimeouts, saveRecorderTimeouts, validRecorderTimeout } from './qa-recorder-settings'

  let { disabled }: { disabled: boolean } = $props()
  const initial = readRecorderTimeouts()
  let navigation = $state<number | undefined>(initial.navigation)
  let action = $state<number | undefined>(initial.action)
  let status = $state('')
  let failed = $state(false)

  function save(event: SubmitEvent) {
    event.preventDefault()
    if (disabled || !validRecorderTimeout(navigation) || !validRecorderTimeout(action)) return
    try {
      saveRecorderTimeouts(navigation, action)
      status = 'Настройки записи сохранены.'
      failed = false
    } catch {
      status = 'Не удалось сохранить настройки записи.'
      failed = true
    }
  }
</script>

<div class="settings-content">
  <form class="settings-card workspace-card" onsubmit={save}>
    <div><h3>Запись автотестов</h3><p>Настройки применяются к новым записям во всех проектах.</p></div>
    <div class="workspace-fields">
      <label class="workspace-field">Ждать загрузку страницы, сек.<FieldFrame>
        <input aria-label="Ждать загрузку страницы" type="number" min="1" max="120" step="1" required {disabled} bind:value={navigation} oninput={() => { status = '' }} />
      </FieldFrame><small>Например, 20 секунд после перехода по адресу.</small></label>
      <label class="workspace-field">Ждать элемент перед действием, сек.<FieldFrame>
        <input aria-label="Ждать элемент перед действием" type="number" min="1" max="120" step="1" required {disabled} bind:value={action} oninput={() => { status = '' }} />
      </FieldFrame><small>Например, 30 секунд до появления кнопки или поля ввода.</small></label>
    </div>
    <div class="actions"><button class="button primary" title="Применить время ожидания к новым записям во всех проектах" {disabled}>Сохранить настройки записи</button></div>
    {#if status}<p role="status" class:failed>{status}</p>{/if}
  </form>
</div>

<style>
  .workspace-card { max-width:680px; margin-inline:auto; display:grid; gap:12px; }
  h3 { margin:0 0 4px; font-size:14px; }
  p { margin:0; color:var(--muted); font-size:12px; }
  .failed { color:var(--danger); }
</style>
