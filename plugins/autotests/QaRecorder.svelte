<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import QaPythonEditor from './QaPythonEditor.svelte'
  import { invoke, confirmAction } from './workspace-bridge'

  type Row = { id: string; label: string; action?: string; locator?: string | null; choices?: string[]; expected?: string; model_options?: string[]; group_id?: number }
  type Snapshot = { recording: boolean; message: string; failed: boolean; rows: Row[]; code: string }
  let { projectId, settings, active, endpoint = 'http://127.0.0.1:1234/v1', defaultModel = '', onStarted, onSaved, onBack }:
    { projectId: string; settings: { url: string; navigationMs: number; actionMs: number }; active: boolean; endpoint?: string; defaultModel?: string; onStarted: (url: string) => void; onSaved: () => void; onBack: () => void } = $props()

  const checks = [
    ['visible', 'Виден'], ['hidden', 'Скрыт или отсутствует'], ['contains_text', 'Содержит текст'],
    ['exact_text', 'Текст совпадает'], ['enabled', 'Доступен'], ['disabled', 'Недоступен'],
  ]
  const actions: Record<string, string> = {
    click: 'Нажать', fill: 'Заполнить', select: 'Выбрать', check: 'Отметить', uncheck: 'Снять отметку',
  }
  let draft = $state<Snapshot | null>(null)
  let url = $state(untrack(() => settings.url))
  let current = $state<string | null>(null)
  let manual = $state<string | null>(null)
  let saving = $state(false)
  let pending = $state(false)
  let savedCode = $state<string | null>(null)
  let error = $state('')
  let check = $state('visible')
  let checkOpen = $state(false)
  let testName = $state('')
  const modelEndpoint = untrack(() => endpoint)
  const modelId = untrack(() => defaultModel)
  let selected = $derived(draft?.rows.find(row => row.id === current && row.action))
  const title = 'Запись теста'
  let code = $derived(manual ?? draft?.code ?? '')

  let queue: Promise<boolean> = Promise.resolve(true)
  let enqueued = 0
  let commandsPending = 0

  function send(op: string, data: Record<string, unknown> = {}) {
    if (op === 'status' && enqueued) return Promise.resolve(false)
    enqueued += 1
    if (op !== 'status') {
      commandsPending += 1
      pending = true
    }
    const next = queue.then(async () => {
      if (op !== 'status') error = ''
      try {
        draft = await invoke<Snapshot>('qa_record', { request: { op, ...data }, projectId })
        return true
      } catch (reason) {
        error = String(reason)
        return false
      } finally {
        enqueued -= 1
        if (op !== 'status') pending = --commandsPending > 0
      }
    })
    queue = next
    return next
  }

  $effect(() => {
    if (!active || !draft?.recording) return
    const id = setInterval(() => { void send('status') }, 350)
    return () => clearInterval(id)
  })

  function recordingActive() { return draft?.recording === true }

  async function start(event?: SubmitEvent) {
    event?.preventDefault()
    if (pending || draft?.recording || !url.trim()) return
    if ((draft?.rows.length || manual !== null) && !await confirmAction('Очистить текущий черновик и начать запись заново?')) return
    if (await send('start', { mode: 'test', url, timeouts: { navigationMs: settings.navigationMs, actionMs: settings.actionMs } })) {
      if (recordingActive()) onStarted(url)
      current = null
      manual = null
      savedCode = null
      checkOpen = false
    }
  }

  onMount(() => () => { if (draft?.recording) void send('stop') })

  async function save() {
    saving = true
    try {
      if (draft?.recording && !await send('stop')) return
      if (await send('save', { code: manual, name: testName })) {
        savedCode = code
        onSaved()
      }
    } finally { saving = false }
  }

  async function back() {
    if ((draft?.recording || (draft?.rows.length && code !== savedCode)) && !await confirmAction('Закрыть панель и выйти из записи?')) return
    if (draft?.recording && !await send('stop')) return
    onBack()
  }

  async function addCheck(fromRow = false) {
    if (fromRow && !selected) return
    const ok = await send(fromRow ? 'assert_from_row' : 'inspect',
      fromRow ? { id: selected?.id, kind: check } : { kind: check })
    if (ok) checkOpen = false
  }

  async function remove(row: Row) {
    if (await send('remove', { id: row.id }) && current === row.id) current = null
  }

  function choose(row: Row) {
    current = row.id
    if (row.action && draft?.recording) void send('highlight', { id: row.id })
  }
</script>

<section class="recorder" aria-label={title}>
  <header>
    <div><h3>{title}</h3><p>Действия из Edge появятся здесь. Код можно поправить перед сохранением.</p></div>
    <button class="button" disabled={pending || saving} onclick={back}>Закрыть черновик</button>
  </header>

  <form class="toolbar address" onsubmit={start}>
    <input class="control-field" aria-label="Адрес сайта" placeholder="https://…" bind:value={url} required disabled={draft?.recording} />
    {#if draft?.recording}
      <button class="button" type="button" disabled={pending || saving} onclick={() => send('stop')}>Остановить</button>
    {:else}
      <button class="button primary" type="submit" disabled={pending || saving}>{pending ? 'Запускаю Edge…' : 'Начать запись'}</button>
    {/if}
  </form>

  {#if draft}
    <div class="toolbar">
      <button class="button" onclick={() => send('group')}>Новый шаг</button>
      <button class="button" onclick={() => send('auto')}>Автоимена</button>
      <button class="button" aria-expanded={checkOpen} disabled={!draft.recording && !selected}
        onclick={() => { checkOpen = !checkOpen }}>Добавить проверку</button>
    </div>
    {#if checkOpen}
      <div class="toolbar check-chooser">
        <label class="assert-label">Что проверяем
          <select class="control-field" bind:value={check} aria-label="Тип проверки">{#each checks as [key, label]}<option value={key}>{label}</option>{/each}</select>
        </label>
        <button class="button" disabled={!draft.recording} onclick={() => addCheck()}>Выбрать элемент в Edge</button>
        <button class="button" disabled={!selected} onclick={() => addCheck(true)}>Взять из выбранной строки</button>
      </div>
    {/if}

    <div class="table-wrap">
      <table>
        <thead><tr><th>Шаг Allure</th><th>Действие</th><th>Локатор</th><th aria-label="Дополнительно"></th></tr></thead>
        <tbody>
          {#each draft.rows as row (row.id)}
            <tr class:group={!row.action} class:chosen={current === row.id}>
              <td><input class="control-field" aria-label="Имя шага Allure" value={row.label} onfocus={() => choose(row)}
                onchange={(event) => send('edit', { id: row.id, field: 'label', value: event.currentTarget.value })} /></td>
              <td>
                {#if row.action === 'contains_text' || row.action === 'exact_text'}
                  <input class="control-field" aria-label="Ожидаемый текст" placeholder="Ожидаемый текст" value={row.expected ?? ''}
                    onfocus={() => choose(row)}
                    onchange={(event) => send('edit', { id: row.id, field: 'expected', value: event.currentTarget.value })} />
                {:else if row.action}
                  <button class="button quiet" class:missing={!row.locator} onclick={() => choose(row)}>{checks.find(([id]) => id === row.action)?.[1] ?? (actions[row.action] ?? row.action)}</button>
                {:else}
                  <span class="muted">Группа шагов</span>
                {/if}
              </td>
              <td>
                {#if row.action}
                  <select class="control-field" aria-label="Локатор" value={row.locator ?? ''} disabled={!row.choices?.length}
                    onfocus={() => choose(row)}
                    onchange={(event) => send('edit', { id: row.id, field: 'locator', value: event.currentTarget.value })}>
                    {#if !row.locator}<option value="">Не подтверждён</option>{/if}
                    {#each row.choices ?? [] as choice (choice)}<option value={choice}>{row.model_options?.includes(choice) ? 'Модель: ' : ''}{choice}</option>{/each}
                  </select>
                {/if}
              </td>
              <td>
                {#if row.action}
                  <details class="actions">
                    <summary class="accent-button" aria-label="Действия строки" onclick={() => choose(row)}>···</summary>
                    <div class="popup">
                      <label>Свой CSS<input class="control-field" type="text" aria-label="Свой CSS" placeholder="#selector" disabled={!draft.recording}
                        onchange={(event) => send('verify', { id: row.id, css: event.currentTarget.value })} /></label>
                      <button class="button" disabled={!modelId.trim()} onclick={() => send('suggest', { id: row.id, endpoint: modelEndpoint, model: modelId })}>Подобрать локатор моделью</button>
                      <button class="button" disabled={!modelId.trim()} onclick={() => send('suggest_name', { id: row.id, endpoint: modelEndpoint, model: modelId })}>Предложить имя шага</button>
                      <button class="button" onclick={() => remove(row)}>Удалить действие</button>
                    </div>
                  </details>
                {:else}
                  <button class="button quiet" aria-label="Удалить группу шагов" title="Оставить действия без группы" onclick={() => remove(row)}>×</button>
                {/if}
              </td>
            </tr>
          {:else}
            <tr><td class="muted" colspan="4">Пока нет действий. Перейди в Edge и пройди сценарий.</td></tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="code-head"><span>Python</span>
      {#if manual !== null}<button class="button" onclick={async () => { if (await confirmAction('Заменить ручные правки кодом из записи?')) manual = null }}>Вернуть код из записи</button>{/if}
    </div>
    <QaPythonEditor value={code} onChange={(value) => { manual = value }} />
    <div class="toolbar">
      <input class="control-field" aria-label="Имя сценария" placeholder="Имя, например cart_checkout" bind:value={testName} />
      <button class="button primary" disabled={saving || pending || !draft.rows.some(row => row.action)} onclick={save}>Сохранить тест</button>
      <span class="muted">{manual !== null ? 'Ручные правки сохранены в черновике' : ''}</span>
    </div>
  {/if}
  {#if error || draft?.message}<p role="status" class:missing={!!error || !!draft?.failed}>{error || draft?.message}</p>{/if}
</section>

<style>
  .recorder { display:grid; gap:12px; border-top: 1px solid var(--border); padding:15px 0; margin-top:13px; }
  header,.toolbar,.code-head {display:flex; align-items:center; gap:8px; flex-wrap:wrap;}
  header,.code-head {justify-content:space-between;}
  h3,p {margin:0;} h3 {font-size:14px;}
  p,.muted {color:var(--muted);font-size:12px;}
  .address input {flex:1;min-width:130px;}
  .assert-label {display:inline-flex;align-items:center;gap:6px;}
  .table-wrap {border:1px solid var(--border);border-radius:var(--card-radius);}
  table {width:100%;border-collapse:collapse;table-layout:fixed;font-size:12px;}
  th,td {padding:5px 7px;text-align:left;border-bottom:1px solid var(--border);}
  th {font-weight:600;}
  tr:last-child td {border-bottom:0;}
  th:nth-child(2) {width:23%;}
  th:nth-child(4) {width:39px;}
  td input,td select {width:100%;border-color:transparent;}
  tr.group,tr.chosen {background:var(--selected);}
  .missing {color:var(--danger);}
  .actions {position:relative;}
  .actions summary {list-style:none;padding-inline:4px;}
  .popup {position:absolute;z-index:2;right:0;min-width:215px;display:grid;gap:6px;padding:8px;
    background:var(--raised);border:1px solid var(--border);border-radius:var(--card-radius);}
  .popup label {display:grid;gap:4px;}
  .code-head {font-size:12px;}
  .check-chooser {padding:8px;border:1px solid var(--border);border-radius:var(--card-radius);}
</style>
