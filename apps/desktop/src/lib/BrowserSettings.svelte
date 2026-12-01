<script lang="ts">
  import { commands, maxBrowserBudget, type BrowserSettings } from './browser-settings'

  let { settings, onSave, disabled = false }: {
    settings: BrowserSettings
    onSave: (settings: BrowserSettings) => Promise<void>
    disabled?: boolean
  } = $props()

  let budget = $state<number>()
  let busy = $state(false)
  let error = $state('')

  async function save(next: BrowserSettings) {
    busy = true
    error = ''
    try { await onSave(next) }
    catch (failure) { error = String(failure) }
    finally { busy = false }
  }
</script>

<section class="browser-settings">
  <form class="budget" onsubmit={(event) => {
    event.preventDefault()
    if (budget === undefined) return
    void save({ ...settings, budget }).then(() => { if (!error) budget = undefined })
  }}>
    <label for="browser-budget">Максимум действий на запрос</label>
    <div>
      <input id="browser-budget" type="number" required min="1" max={maxBrowserBudget} step="1"
        value={budget ?? settings.budget} disabled={disabled || busy}
        oninput={(event) => budget = event.currentTarget.valueAsNumber} />
      <button class="button" disabled={disabled || busy || budget === undefined || budget === settings.budget}>Сохранить</button>
    </div>
  </form>
  <fieldset disabled={disabled || busy}>
    <legend>Команды браузера в чате</legend>
    {#each commands as command (command.kind)}
      <label class="command">
        <input type="checkbox" checked={!settings.disabled.includes(command.kind)} onchange={(event) => {
          const enabled = event.currentTarget.checked
          event.currentTarget.checked = !settings.disabled.includes(command.kind)
          void save({ ...settings, disabled: enabled
            ? settings.disabled.filter(kind => kind !== command.kind) : [...settings.disabled, command.kind] })
        }} />
        <span><strong>{command.label}</strong><small>{command.description}</small></span>
      </label>
    {/each}
  </fieldset>
  {#if error}<p class="status error" role="status">{error}</p>{/if}
</section>

<style>
  .browser-settings { overflow: auto; display: grid; gap: 16px; padding: 16px 20px; }
  .budget, fieldset { display: grid; gap: 8px; }
  .budget div { display: flex; gap: 8px; }
  .budget input { width: 5rem; min-height: 28px; padding: 4px 6px; border: 1px solid var(--field-border); border-radius: 4px; background: var(--raised); color: inherit; }
  fieldset { margin: 0; padding: 8px 0; border: 0; }
  .command { display: flex; gap: 8px; align-items: flex-start; }
  .command small { display: block; color: var(--muted); }
</style>
