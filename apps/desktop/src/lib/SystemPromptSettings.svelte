<script lang="ts">
  import { defaultSystemPrompt } from './chat-prompt'

  let { prompt, onSave, disabled }: {
    prompt: string
    onSave: (value: string) => Promise<void>
    disabled: boolean
  } = $props()

  let draft = $state<string>()
  let value = $derived(draft ?? prompt)
  let status = $state('')
  let failed = $state(false)

  async function save(next: string) {
    failed = false
    status = ''
    try {
      await onSave(next)
      draft = undefined
      status = 'Сохранено.'
    } catch (error) {
      failed = true
      status = String(error)
    }
  }
</script>

<form onsubmit={(event) => { event.preventDefault(); void save(value) }}>
  <label for="system-prompt">Системный промпт</label>
  <textarea id="system-prompt" rows="5" {value} {disabled} aria-describedby="system-prompt-hint"
    oninput={(event) => { draft = event.currentTarget.value; status = '' }}></textarea>
  <small id="system-prompt-hint">Действует со следующего сообщения во всех чатах. Чтобы отключить промпт, сохраните пустое поле.</small>
  <div class="actions">
    <button class="button primary" disabled={disabled || value === prompt}>Сохранить</button>
    <button type="button" class="button" {disabled}
      onclick={() => void save(defaultSystemPrompt)}>Вернуть по умолчанию</button>
  </div>
  {#if status}<small role="status" class:error={failed}>{status}</small>{/if}
</form>

<style>
  form { display: grid; gap: 8px; max-width: 680px; }
  textarea { width: 100%; min-height: 5em; padding: 8px; resize: vertical; font: inherit; line-height: 1.45;
    color: inherit; background: var(--raised); border: 1px solid var(--field-border); border-radius: 4px; }
  small { color: var(--muted); }
  .error { color: var(--danger); }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
