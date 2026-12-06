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

<section class="settings-card browser-settings">
  <h2>Браузер</h2>
  <p>В чате нажмите кнопку с глобусом и введите адрес. Например, «Найди кнопку „Войти“». Команды работают в активной вкладке. Для браузера нужны Edge и Playwright.</p>
  <details>
    <summary>Вложения и требования к браузеру</summary>
    <p>В поле сообщения нажмите «+» или вставьте картинку из буфера. Поддерживаются PNG, JPEG и WebP до 8 МБ каждый, не более четырёх за раз. Выберите локальную модель с поддержкой изображений.</p>
    <p>Для вложений нужен Python. Если запись автотестов уже работает, окружение готово. Для новой установки выполните в PowerShell следующие команды.</p>
    <code>py -m venv "$env:LOCALAPPDATA/MySimpleAI/qa-venv"</code>
    <code>&amp; "$env:LOCALAPPDATA/MySimpleAI/qa-venv/Scripts/python.exe" -m pip install playwright==1.65.3</code>
    <p>Edge открывается в отдельном сеансе. Для анализа страницы чат передаёт её видимый текст и элементы локальной модели.</p>
  </details>
  <form class="budget" onsubmit={(event) => {
    event.preventDefault()
    if (budget === undefined) return
    void save({ ...settings, budget }).then(() => { if (!error) budget = undefined })
  }}>
    <label for="browser-budget">Максимум действий на запрос</label>
    <small id="limit-help">От 1 до 24. Например, 8 ограничит один запрос восемью действиями.</small>
    <div>
      <input id="browser-budget" aria-describedby="limit-help" type="number" required min="1" max={maxBrowserBudget} step="1"
        value={budget ?? settings.budget} disabled={disabled || busy}
        oninput={(event) => budget = event.currentTarget.valueAsNumber} />
      <button class="button" title="Применить лимит к следующим запросам" disabled={disabled || busy || budget === undefined || budget === settings.budget}>Сохранить</button>
    </div>
  </form>
  <fieldset disabled={disabled || busy}>
    <legend>Команды браузера в чате</legend>
    {#each commands as command (command.kind)}
      <label class="command">
        <input type="checkbox" title="Разрешить или запретить эту команду для всех диалогов" checked={!settings.disabled.includes(command.kind)} onchange={(event) => {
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
  .browser-settings { display:grid; gap:10px; margin-top:12px; font-size:13px; }
  h2, p { margin:0; }
  h2 { font-size:15px; }
  p, small { color:var(--muted); font-size:12px; line-height:1.5; }
  .error { color:var(--danger); }
  summary { cursor:pointer; }
  details p, code { display:block; margin-top:8px; overflow-wrap:anywhere; }
  .budget, fieldset { display: grid; gap: 8px; }
  .budget div { display: flex; gap: 8px; }
  .budget input { width: 5rem; min-height: 28px; padding: 4px 6px; border: 1px solid var(--field-border); border-radius: 4px; background: var(--raised); color: inherit; }
  fieldset { margin: 0; padding: 8px 0; border: 0; }
  .command { display: flex; gap: 8px; align-items: flex-start; }
  .command small { display: block; color: var(--muted); }
</style>
