<script lang="ts">
  type DemoResult = {
    ok: boolean
    tests: readonly { name: string; status: string }[]
    message: string
    resultsPath?: string
  }

  let { runDemo, runProject, unavailableReason }: {
    runDemo?: () => Promise<DemoResult>
    runProject?: () => Promise<DemoResult | null>
    unavailableReason?: string
  } = $props()

  let running = $state<'demo' | 'project'>()
  let mode = $state<'demo' | 'project'>('demo')
  let result = $state<DemoResult>()
  let error = $state('')

  async function check(kind: 'demo' | 'project') {
    const run = kind === 'demo' ? runDemo : runProject
    if (!run || running) return
    running = mode = kind
    result = undefined
    error = ''
    try {
      result = (await run()) ?? undefined
    } catch (reason) {
      error = reason instanceof Error ? reason.message :
        'Не удалось запустить проверку. Проверь доступность Python с зависимостями плагина и Microsoft Edge.'
    } finally {
      running = undefined
    }
  }
</script>

<section class="settings-card autotests-preview" aria-labelledby="autotests-preview-title">
  <h2 id="autotests-preview-title">Локальная проверка</h2>
  <p id="autotests-preview-help">Запишет и воспроизведёт один клик на встроенной странице. Использует временный проект, не открывает внешние сайты и не требует модели.</p>
  <button type="button" class="button primary" disabled={!runDemo || !!running}
    aria-describedby="autotests-preview-help" onclick={() => check('demo')}>
    {running === 'demo' ? 'Выполняю проверку…' : 'Проверить автотесты'}
  </button>
  {#if runProject}
    <h2>Сценарии проекта</h2>
    <p id="autotests-project-help">Выбери свои файлы test_*.py в папке scenarios. Приложение запустит выбранные Python-тесты от твоего имени и сохранит результаты в папке runs проекта. Для тестов нужны Python, зависимости плагина и Microsoft Edge.</p>
    <button type="button" class="button" disabled={!!running} aria-describedby="autotests-project-help" onclick={() => check('project')}>
      {running === 'project' ? 'Выполняю сценарии…' : 'Выбрать сценарии'}
    </button>
  {/if}
  {#if !runDemo}
    <p role="status">{unavailableReason ?? 'Для проверки нужны Python с зависимостями плагина и Microsoft Edge.'}</p>
  {:else if error}
    <p role="alert" class="error">{error}</p>
  {:else if result}
    <p role={result.ok ? 'status' : 'alert'} class:error={!result.ok}>
      {mode === 'demo' && result.ok ? 'Демотест прошёл.' : result.message}
    </p>
    {#if result.resultsPath}<p>Результаты прогона сохранены в <code>{result.resultsPath}</code>.</p>{/if}
    {#if result.tests.length}
      <ul aria-label="Результаты">
        {#each result.tests as row}
          <li>{row.name}: {row.status === 'passed' ? 'пройден' : row.status === 'failed' ? 'не пройден' : row.status}</li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .autotests-preview { margin-top: 12px; display: grid; gap: 8px; }
  h2, p, ul { margin: 0; }
  h2 { font-size: 15px; }
  p, ul { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  ul { padding-inline-start: 20px; }
  .error { color: var(--danger); }
  .autotests-preview > .button { justify-self: start; }
</style>
