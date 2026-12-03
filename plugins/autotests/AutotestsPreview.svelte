<script lang="ts">
  type DemoResult = {
    ok: boolean
    tests: readonly { name: string; status: string }[]
    message: string
  }

  let { runDemo, unavailableReason }: {
    runDemo?: () => Promise<DemoResult>
    unavailableReason?: string
  } = $props()

  let running = $state(false)
  let result = $state<DemoResult>()
  let error = $state(false)

  async function check() {
    if (!runDemo || running) return
    running = true
    result = undefined
    error = false
    try {
      result = await runDemo()
    } catch {
      error = true
    } finally {
      running = false
    }
  }
</script>

<section class="settings-card autotests-preview" aria-labelledby="autotests-preview-title">
  <h2 id="autotests-preview-title">Локальная проверка</h2>
  <p id="autotests-preview-help">Запишет и воспроизведёт один клик на встроенной странице. Использует временный проект, не открывает внешние сайты и не требует модели.</p>
  <button type="button" class="button primary" disabled={!runDemo || running}
    aria-describedby="autotests-preview-help" onclick={check}>
    {running ? 'Выполняю проверку…' : 'Проверить автотесты'}
  </button>
  {#if !runDemo}
    <p role="status">{unavailableReason ?? 'Для проверки нужны Python с зависимостями плагина и Microsoft Edge.'}</p>
  {:else if error}
    <p role="alert" class="error">Не удалось запустить проверку. Убедитесь, что доступны Python, Playwright и Microsoft Edge.</p>
  {:else if result}
    <p role={result.ok ? 'status' : 'alert'} class:error={!result.ok}>
      {result.ok ? 'Демотест прошёл.' : 'Демотест не прошёл. Проверьте доступность Python, Playwright и Microsoft Edge.'}
    </p>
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
  .autotests-preview { display: grid; gap: 8px; }
  h2, p, ul { margin: 0; }
  h2 { font-size: 15px; }
  p, ul { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  ul { padding-inline-start: 20px; }
  .error { color: var(--danger); }
  .autotests-preview > .button { justify-self: start; }
</style>