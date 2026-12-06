<script lang="ts">
  import { untrack } from 'svelte'
  import { invoke, preferences, modelProfile } from './workspace-bridge'
  import QaPythonEditor from './QaPythonEditor.svelte'
  import QaRecorder from './QaRecorder.svelte'
  import { readRecorderTimeouts, readProjectStartUrl, rememberProjectStartUrl } from './qa-recorder-settings'
  import type { QaRunDetail } from './qa-run-detail'
  import QaRunView from './QaRunView.svelte'
  import FieldFrame from '../../apps/src/lib/FieldFrame.svelte'
  import Icon from '../../apps/src/lib/Icon.svelte'
  import PanelDivider from '../../apps/src/lib/PanelDivider.svelte'
  import DeleteDialog from '../../apps/src/lib/DeleteDialog.svelte'

  type Project = { id: string; name: string }
  type Status = { ready: boolean }
  type Entry = { file: string; role: 'test' | 'idle' | 'before' | 'after' }
  type Result = { success: boolean; output: string; reportDir: string }
  let { active }: { active: boolean } = $props()
  const projectKey = 'qa.active-project.v1'
  function getProject() {
    try { return preferences.getItem(projectKey) || 'default' }
    catch { return 'default' }
  }
  let projectId = $state(getProject())
  let projects = $state<Project[]>([])
  let workspaceWidth = $state(0)
  let reportIds = $state<string[]>([])
  let reportsUnavailable = $state(false)
  let reportDialog: { open: (message: string) => Promise<void> }
  let pendingReport: { project: string; id: string } | null = null
  const reportDateFormat = new Intl.DateTimeFormat('ru', { dateStyle: 'short', timeStyle: 'medium' })
  function reportDate(id: string) { return reportDateFormat.format(Number(id) / (id.length >= 16 ? 1e6 : 1)) }
  let preferredProjectWidth = $state(176)
  let maxProjectWidth = $derived(workspaceWidth ? Math.max(112, Math.min(340, workspaceWidth - 346)) : 340)
  let projectWidth = $derived(Math.min(preferredProjectWidth, maxProjectWidth))
  let preferredReportWidth = $state(188)
  let maxReportWidth = $derived(workspaceWidth ? Math.max(136, Math.min(290, workspaceWidth - projectWidth - 210)) : 290)
  let reportWidth = $derived(Math.min(preferredReportWidth, maxReportWidth))
  let creatingProject = $state(false)
  let projectName = $state('')
  let workers = $state(1)
  const headedKey = 'qa.show-browser.v1'
  function getHeaded() {
    try { return preferences.getItem(headedKey) === 'true' }
    catch { return false }
  }
  let headed = $state(getHeaded())
  $effect(() => {
    const value = headed
    try { preferences.setItem(headedKey, String(value)) } catch { /* optional */ }
  })
  let info = $state<Status | null>(null)
  let runId = $state<string | null>(null)
  let runDetail = $state<QaRunDetail | null>(null)
  let runError = $state('')
  let loadingRun = $state(false)
  let creatingRun = $state(false)
  let runRequest = 0

  let selected = $state<string[]>([])
  let panel = $state<'tests' | 'run'>('tests')
  let entries = $state<Entry[]>([])
  let regular = $derived(entries.filter(e => e.role === 'test'))
  let preconditions = $derived(entries.filter(e => e.role === 'before'))
  let postconditions = $derived(entries.filter(e => e.role === 'after'))
  let inactive = $derived(entries.filter(e => e.role === 'idle'))

  let normal = $derived(regular.map(e => e.file))
  let source = $state<{ file: string; original: string; code: string } | null>(null)
  let removeFile: string | null = null
  let deleteDialog: { open: (message: string) => Promise<void> }
  let refreshing = $state(false)
  const plural = new Intl.PluralRules('ru')
  let busy = $state(false)
  let message = $state('')
  let failed = $state(false)
  let editor = $state<{ url: string; navigationMs: number; actionMs: number } | null>(null)

  async function catalog<T>(op: string, extra: Record<string, unknown> = {}) {
    return await invoke<T>('qa_library', { request: { op, ...extra }, projectId })
  }

  function update(current: Entry[]) {
    selected = current.filter(e => e.role === 'test' &&
      (selected.includes(e.file) || !entries.some(old => old.file === e.file && old.role === 'test')))
      .map(e => e.file)
    entries = current
  }

  async function refreshReports() {
    try {
      reportIds = await invoke<string[]>('qa_reports', { projectId })
      reportsUnavailable = false
    } catch {
      reportIds = []
      reportsUnavailable = true
    }
  }

  function closeRun() {
    runRequest++
    runId = null
    runDetail = null
    runError = ''
    loadingRun = false
  }

  async function openRun(id: string) {
    const request = ++runRequest
    runId = id
    panel = 'run'
    creatingRun = false
    runDetail = null
    runError = ''
    loadingRun = true
    try {
      const current = await invoke<QaRunDetail>('qa_run_detail', {projectId, id})
      if (request === runRequest) runDetail = current
    } catch (error) {
      if (request === runRequest) runError = String(error)
    } finally { if (request === runRequest) loadingRun = false }
  }

  function newRun() {
    closeRun()
    panel = 'tests'
    selected = []
    creatingRun = true
    message = ''
  }

  async function downloadReport(id: string) {
    await change(async () => {
      if (await invoke<boolean>('qa_download_report', { projectId, id })) message = 'HTML сохранён.'
    })
  }

  function confirmReportDelete(id: string) {
    pendingReport = { project: projectId, id }
    void reportDialog.open(`Результаты прогона от ${reportDate(id)} будут перемещены в папку удалённых прогонов. Скачанные HTML-файлы не изменятся.`)
  }

  async function deleteReport() {
    const target = pendingReport
    pendingReport = null
    if (!target || target.project !== projectId) return
    await change(async () => {
      await invoke('qa_delete_report', { projectId: target.project, id: target.id })
      reportIds = reportIds.filter(id => id !== target.id)
      if (runId === target.id) {
        closeRun()
        const next = reportIds[0]
        if (next) await openRun(next)
        else panel = 'tests'
      }
      message = 'Прогон удалён. Сохранённые HTML-файлы не изменились.'
    })
  }

  async function refresh(showNotice = false) {
    if (refreshing) return
    refreshing = true
    if (showNotice) {
      message = 'Обновляю список сценариев…'
      failed = false
    }
    try {
      projects = await invoke<Project[]>('qa_projects')
      if (!projects.some(project => project.id === projectId)) projectId = 'default'
      await refreshReports()
      if (runId && !reportIds.includes(runId)) {
        closeRun()
        if (panel === 'run') panel = 'tests'
      }
      info = await invoke<Status>('qa_status', { projectId })
      if (!info.ready) {
        if (showNotice) message = 'Список недоступен: не настроена среда Python.'
        return
      }
      const current = await catalog<Entry[]>('list')
      update(current)
      if (showNotice) {
        const word = ({ one: 'сценарий', few: 'сценария', many: 'сценариев', other: 'сценария', zero: 'сценариев', two: 'сценария' })[plural.select(current.length)]
        message = `Список обновлён: ${current.length} ${word}.`
      }
    } catch (error) {
      message = String(error)
      failed = true
    } finally { refreshing = false }
  }

  async function selectProject(id: string) {
    if (busy || refreshing || editor || source || id === projectId) return
    projectId = id
    reportIds = []
    reportsUnavailable = false
    entries = []
    selected = []
    closeRun()
    creatingRun = false
    if (panel === 'run') panel = 'tests'
    message = ''
    try { preferences.setItem(projectKey, id) } catch { /* optional */ }
    await refresh()
  }

  async function createProject(event: SubmitEvent) {
    event.preventDefault()
    if (busy || refreshing || editor || source || !projectName.trim()) return
    const request: { created?: Project } = {}
    await change(async () => {
      request.created = await invoke<Project>('qa_create_project', { name: projectName.trim() })
    })
    if (!request.created) return
    creatingProject = false
    projectName = ''
    await selectProject(request.created.id)
  }

  async function change(action: () => Promise<void>) {
    if (busy) return
    busy = true
    failed = false
    message = ''
    try { await action() }
    catch (error) { failed = true; message = String(error) }
    finally { busy = false }
  }

  function name(file: string) {
    return file === 'login_flow.py' ? 'Сценарий входа' : file.replace(/^test_/, '').replace(/\.py$/, '').replaceAll('_', ' ')
  }

  async function edit(file: string) {
    await change(async () => {
      const current = await catalog<{code:string}>('read', {file})
      source = {file, original: current.code, code: current.code}
    })
  }

  async function save() {
    if (!source) return
    const {file, original, code} = source
    await change(async () => {
      update(await catalog<Entry[]>('save', {file, original, code}))
      if (source?.file === file) source.original = code
      message = 'Изменения сохранены.'
    })
  }

  function closeCode() {
    if (source && source.code !== source.original && !window.confirm('Закрыть без сохранения изменений?')) return
    source = null
  }

  async function assign(file: string, role: string) {
    await change(async () => {
      update(await catalog<Entry[]>('role', {file, role}))
      message = 'Роль сценария сохранена.'
    })
  }

  function confirmTrash(file: string) {
    removeFile = file
    void deleteDialog.open(`Убрать «${name(file)}» из списка? Код останется в локальной папке удалённых сценариев.`)
  }

  async function trash() {
    const file = removeFile
    if (!file) return
    busy = true
    try {
      update(await catalog<Entry[]>('trash', {file}))
      removeFile = null
      failed = false
      message = 'Сценарий убран из списка.'
    } finally { busy = false }
  }

  $effect(() => { if (active) untrack(() => { void refresh() }) })

  function openRecorder() {
    if (!info?.ready || busy || refreshing || editor || source) return
    const { navigation, action } = readRecorderTimeouts()
    editor = { url: readProjectStartUrl(projectId), navigationMs: navigation * 1000, actionMs: action * 1000 }
    panel = 'tests'
  }

  function finishRecording() {
    editor = null
    void refresh()
  }

  async function run(files: string[], standalone = false) {
    if (busy || !files.length) return
    busy = true
    failed = false
    message = headed ? 'Запускаю выбранные тесты в окне Edge…' : 'Запускаю выбранные тесты в фоновом Edge…'
    try {
      const result = await invoke<Result>('qa_run', { files: [...files], standalone, projectId, workers: standalone ? 1 : workers, headed })
      const id = result.reportDir.split(/[\\/]/).at(-1)
      message = ''
      await refreshReports()
      if (id) await openRun(id)
    } catch (error) {
      message = String(error)
      failed = true
    } finally { busy = false }
  }
</script>

<section class="qa" hidden={!active} aria-label="Автотесты"
  bind:clientWidth={workspaceWidth} style:--qa-projects-width={projectWidth + 'px'} style:--qa-reports-width={reportWidth + 'px'}>
  <aside class="folder-panel" aria-label="Проекты автотестов">
    <div class="panel-heading">
      <strong>Проекты</strong>
      <button class="accent-button" type="button" title="Новый проект" aria-label="Новый проект"
        disabled={busy || refreshing || !!editor || !!source} aria-expanded={creatingProject}
        onclick={() => { creatingProject = !creatingProject }}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#if creatingProject}
        <form class="project-form" onsubmit={createProject}>
          <FieldFrame><input aria-label="Название проекта" placeholder="Название проекта" required maxlength="64" bind:value={projectName} /></FieldFrame>
          <div class="project-actions">
            <button class="button primary" disabled={busy || !projectName.trim()}>Создать проект</button>
            <button class="accent-button" type="button" aria-label="Отмена" title="Отмена"
              onclick={() => { creatingProject = false }}><Icon name="close" size={14} /></button>
          </div>
        </form>
      {/if}
      {#each projects as project (project.id)}
        <div class="note-row" class:active={projectId === project.id}>
          <button type="button" class="folder-root" title={project.name} aria-current={projectId === project.id ? 'true' : undefined}
            disabled={busy || refreshing || !!editor || !!source} onclick={() => selectProject(project.id)}>
            <Icon name="folder" size={16} /><span>{project.name}</span>
          </button>
        </div>
      {/each}
      {#if editor || source}<p class="list-empty">Закрой редактор, чтобы сменить проект.</p>{/if}
    </div>
    <PanelDivider bind:width={() => projectWidth, (value) => preferredProjectWidth = value}
      minWidth={112} maxWidth={maxProjectWidth} storageKey="my-simple-ai-qa-project-list-width" label="Ширина списка проектов" />
  </aside>
  <div class="qa-content">
  <header>
    <div><h2>Автотесты</h2><p>Запись сценариев в Edge, запуск через Pytest, шаги в Allure.</p></div>
    <div class="header-actions">
      <button class="button primary" disabled={!info?.ready || busy || refreshing || !!editor || !!source} onclick={openRecorder}>Записать тест</button>
      <button class="button" disabled={busy || refreshing || !!editor || !!source} onclick={() => refresh(true)}>{refreshing ? 'Обновляю…' : 'Обновить'}</button>
    </div>
  </header>

  {#if info && !info.ready}
    <p class="notice">Среда Python пока не настроена. Установите зависимости в окружение Python из вкладки настроек «Автотесты», затем нажмите «Обновить».</p>
  {/if}

  {#if editor}
    <QaRecorder {projectId} settings={editor} {active} endpoint={modelProfile.server} defaultModel={modelProfile.model}
      onStarted={(url) => rememberProjectStartUrl(projectId, url)}
      onSaved={finishRecording} onBack={() => { editor = null }} />
  {/if}

{#snippet scenarioRows(scenarios: Entry[])}
        <ul>{#each scenarios as entry (entry.file)}
          <li class="scenario">
            <label class="choice">
              {#if entry.role === 'test'}<input type="checkbox" aria-label={'Выбрать ' + name(entry.file)} bind:group={selected} value={entry.file} disabled={busy} />{/if}
              <span><span class="scenario-name">{name(entry.file)}</span><code>{entry.file}</code></span>
            </label>
            <select class="control-field" aria-label={'Роль: ' + name(entry.file)} value={entry.role} disabled={busy}
              onchange={(event) => {
                const control = event.currentTarget
                const value = control.value
                control.value = entry.role
                void assign(entry.file, value)
              }}>
              <option value={entry.file === 'login_flow.py' ? 'idle' : 'test'}>{entry.file === 'login_flow.py' ? 'Не запускать' : 'Тест'}</option>
              <option value="before">Предусловие</option>
              <option value="after">Постусловие</option>
            </select>
            <button class="button" disabled={busy || !info?.ready}
              onclick={() => run([entry.file], entry.role !== 'test')}>{entry.role === 'test' ? 'Запустить' : 'Проверить отдельно'}</button>
            <button class="button" disabled={busy} onclick={() => edit(entry.file)}>Редактировать</button>
            <button class="accent-button" aria-label={'Удалить ' + name(entry.file)} disabled={busy}
              title="Переместить сценарий в папку удалённых" onclick={() => confirmTrash(entry.file)}><Icon name="trash" size={14} /></button>
          </li>
        {/each}</ul>
{/snippet}

  {#if panel === 'run' && runId}
    <section class="block" aria-label="Выбранный прогон">
      <header>
        <div><h3>Прогон</h3><p>{reportDate(runId)}{runDetail?.standalone ? ' · Проверка условия' : ''}</p></div>
        <button type="button" class="button" disabled={busy || loadingRun || !runDetail?.hasReport}
          onclick={() => downloadReport(runId!)}><Icon name="download" size={14} /> Скачать Allure</button>
        <button type="button" class="button" disabled={busy} onclick={() => { closeRun(); panel = 'tests' }}>К списку тестов</button>
      </header>
      {#if loadingRun}<p class="notice" role="status">Загружаю тесты прогона…</p>
      {:else if runError}<p class="failed notice" role="status">{runError}</p>
      {:else if runDetail}
        {#key runId}<QaRunView detail={runDetail} {projectId} {runId} />{/key}
      {/if}
    </section>
  {/if}

  <section class="block" aria-label="Тесты" hidden={panel !== 'tests' || !!editor}>
    {#if source}
      <div class="line"><div><h3>{name(source.file)}</h3><p><code>{source.file}</code></p></div>
        <button class="button" onclick={closeCode}>К списку</button>
      </div>
      <div class="editor"><QaPythonEditor value={source.code} onChange={(value) => { if (source) source.code = value }} /></div>
      <button class="button primary" disabled={busy || source.code === source.original} onclick={save}>Сохранить изменения</button>
    {:else}
      {#if preconditions.length || postconditions.length || inactive.length}
        <section class="condition-block" aria-label="Условия">
          <h3>Условия</h3><p>Выполняются на странице каждого теста и не считаются отдельными тестами.</p>
          {#if preconditions.length}<h4>Предусловия ({preconditions.length})</h4>{@render scenarioRows(preconditions)}{/if}
          {#if postconditions.length}<h4>Постусловия ({postconditions.length})</h4>{@render scenarioRows(postconditions)}{/if}
          {#if inactive.length}<h4>Не включены в прогон</h4>{@render scenarioRows(inactive)}{/if}
        </section>
      {/if}
      {#if creatingRun}<p class="notice">Новый прогон: отметь нужные тесты и нажми «Запустить выбранные».</p>{/if}
      <h3>Обычные тесты ({normal.length})</h3>
      {#if regular.length}
        {@render scenarioRows(regular)}
      {:else}
        <p class="workspace-help">В этом проекте пока нет обычных тестов.</p>
      {/if}
      <div class="commands">
        <label class="run-mode">Режим
          <select class="control-field" aria-label="Режим запуска" bind:value={workers} disabled={busy}>
            <option value={1}>По очереди</option>
            <option value={2}>Параллельно · 2 потока</option>
            <option value={3}>Параллельно · 3 потока</option>
            <option value={4}>Параллельно · 4 потока</option>
          </select>
        </label>
        {#if !creatingRun}<button class="button primary" disabled={!info?.ready || !normal.length || busy} onclick={() => run(normal)}>Запустить все тесты</button>{/if}
        <button class="button" disabled={!info?.ready || !selected.length || busy} onclick={() => run(selected)}>Запустить выбранные</button>
        <label class="choice show-browser">
          <input type="checkbox" bind:checked={headed} disabled={busy} />
          Показывать окно Edge
        </label>
      </div>
    {/if}
  </section>

  {#if message}<p class:failed class="notice" role="status">{message}</p>{/if}
  <DeleteDialog bind:this={reportDialog} heading="Удалить прогон?" onDelete={deleteReport} />
  <DeleteDialog bind:this={deleteDialog} heading="Удалить сценарий?" onDelete={trash} />
  </div>
  <aside class="folder-panel report-panel" aria-label="Прогоны">
    <div class="panel-heading">
      <div><strong>Прогоны</strong><span>{reportIds.length}</span></div>
      <button class="accent-button" type="button" title="Новый прогон" aria-label="Новый прогон"
        disabled={busy || refreshing || !!editor || !!source || !normal.length} onclick={newRun}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#each reportIds as id (id)}
        <div class="note-row list-item-with-action" class:active={panel === 'run' && runId === id}>
          <button class="note-card" type="button" title={reportDate(id)} aria-current={panel === 'run' && runId === id ? 'true' : undefined}
            aria-label={`Прогон от ${reportDate(id)}`} disabled={busy || refreshing || !!editor || !!source} onclick={() => openRun(id)}>{reportDate(id)}</button>
          <button type="button" class="list-delete" title="Переместить прогон в папку удалённых"
            aria-label={`Удалить прогон от ${reportDate(id)}`} disabled={busy || refreshing || !!editor || !!source} onclick={() => confirmReportDelete(id)}>
            <Icon name="trash" size={14} />
          </button>
        </div>
      {:else}
        <p class="list-empty">{reportsUnavailable ? 'Не удалось прочитать прогоны.' : refreshing ? 'Загрузка…' : 'В этом проекте пока нет прогонов.'}</p>
      {/each}
    </div>
    <PanelDivider bind:width={() => reportWidth, (value) => preferredReportWidth = value}
      minWidth={136} maxWidth={maxReportWidth} growLeft storageKey="my-simple-ai-qa-report-list-width" label="Ширина списка прогонов" />
  </aside>
</section>

<style>
  .qa { height:100%; min-height:0; min-width:0; display:grid; grid-template-columns:var(--qa-projects-width) minmax(0,1fr) var(--qa-reports-width); }
  .report-panel { border-inline-end:0; border-inline-start:1px solid var(--border); }
  .report-panel :global(.resize-handle) { inset-inline-start:-7px; inset-inline-end:auto; }
  .report-panel .panel-heading { padding-inline-end:9px; }
  .qa-content { container-type:inline-size; min-height:0; min-width:0; overflow:auto; padding:var(--workspace-padding); }
  .project-form { display:grid; gap:5px; padding:4px 6px; }
  .project-form :global(.field-frame) { --field-height:30px; font-size:12px; }
  .project-actions { display:flex; flex-wrap:wrap; gap:4px; align-items:center; }
  .folder-root:disabled { cursor:default; }
  .folder-root :global(svg) { flex-shrink:0; color:var(--muted); }
  .qa[hidden],.block[hidden] { display: none; }
  header,.line,.commands,.header-actions { display:flex; gap:8px; align-items:center; flex-wrap:wrap; }
  header,.line { justify-content:space-between; }
  h2,h3,h4,p { margin:0; }
  h2 { font-size:16px; font-weight:600; }
  h3 { font-size:13px; font-weight:600; }
  p,.scenario code { color:var(--muted); font-size:12px; line-height:1.45; }
  header p,h3 + p { margin-top:4px; }
  .block { padding:12px 0; }
  .commands,.editor,.notice { margin-top:10px; }
  .run-mode { display:flex; align-items:center; flex-wrap:wrap; gap:7px; font-size:12px; }
  .condition-block { background:var(--surface); border:1px solid var(--border); border-radius:var(--card-radius); padding:10px; margin-bottom:13px; }
  .condition-block h4 { font-size:12px; margin-top:9px; color:var(--muted); }
  .choice { display:flex; gap:7px; align-items:center; min-width:0; }
  .choice input { accent-color:var(--accent); }
  .show-browser { font-size:12px; }
  .show-browser input { margin:0; }
  .scenario { display:grid; grid-template-columns:minmax(0,1fr) max-content max-content max-content 24px;
    align-items:center; gap:7px; padding:8px 10px; border:1px solid var(--border);
    border-radius:var(--card-radius); background:var(--surface); }
  .scenario span { min-width:0; }
  .scenario-name,.scenario code { display:block; overflow-wrap:anywhere; }
  .scenario-name { font-size:13px; font-weight:600; }
  ul { display:grid; gap:5px; padding:0; margin:9px 0; list-style:none; }
  .failed { color:var(--danger); }
  code { overflow-wrap:anywhere; }
  @container (max-width:570px) {
    .scenario { grid-template-columns:minmax(0,1fr) auto 24px; }
    .scenario .button { justify-content:center; }
    .scenario .accent-button { grid-column:3; grid-row:1; }
  }
  @container (max-width:350px) {
    .scenario { grid-template-columns:minmax(0,1fr) 24px; }
    .scenario .accent-button { grid-column:2; }
    .scenario .button, .scenario select { grid-column:1 / -1; }
  }
</style>
