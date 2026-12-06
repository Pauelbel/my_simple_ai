<script lang="ts">
  import { invoke } from './workspace-bridge'
  import type { QaRunDetail, QaRunStep, QaRunAttachment } from './qa-run-detail'
  import Icon from '../../apps/src/lib/Icon.svelte'
  import { runStatus } from './qa-run-detail'
  import { explainQaFailure, uniqueQaDiagnostics } from './qa-failure'

  let { detail, projectId, runId }: { detail:QaRunDetail; projectId:string; runId:string } = $props()
  let selected = $state<string | null>(null)
  let failuresOnly = $state(false)
  const isFailure = (status:string) => ['failed','broken','not_run','unknown'].includes(status)
  let visible = $derived(detail.tests.filter(test => !failuresOnly || isFailure(test.status)))
  let current = $derived(visible.find(test => test.id === selected) ?? visible.find(test => isFailure(test.status)) ?? visible[0])
  function stepDiagnostics(steps:QaRunStep[]): (string | undefined)[] {
    return steps.flatMap(step => [step.statusDetails?.message, ...stepDiagnostics(step.steps ?? [])])
  }
  let rawMessages = $derived(current ? [
    current.message, ...stepDiagnostics(current.steps), ...stepDiagnostics(current.before),
    ...stepDiagnostics(current.after), current.trace,
  ] : [])
  let diagnostics = $derived(uniqueQaDiagnostics(rawMessages))
  let explanation = $derived(current && isFailure(current.status) ? explainQaFailure(current.status, rawMessages) : null)
  let summary = $derived([
    ['passed','прошли'], ['failed','упали'], ['broken','с ошибкой'], ['skipped','пропущены'],
    ['not_run','без результата'], ['unknown','статус неизвестен'],
  ].map(([status, label]) => {
    const n = detail.tests.filter(test => test.status === status).length
    return n ? n + ' ' + label : ''
  }).filter(Boolean).join(' · '))
  let media = $state<{name:string; type:string; source:string; url:string} | null>(null)
  let mediaError = $state('')
  let loading = $state(false)
  let request = 0
  $effect(() => {
    const url = media?.url
    return () => { if (url) URL.revokeObjectURL(url) }
  })
  $effect(() => () => { request++ })
  function resetMedia() { request++; media = null; mediaError = ''; loading = false }
  function choose(id:string) { selected = id; resetMedia() }
  async function preview(item:QaRunAttachment) {
    const revision = ++request
    media = null
    mediaError = ''
    loading = true
    try {
      const encoded = await invoke<string>('qa_run_media', {projectId, id:runId, source:item.source})
      if (request !== revision) return
      const bytes = Uint8Array.from(atob(encoded), character => character.charCodeAt(0))
      media = {name:item.name, type:item.type, source:item.source, url:URL.createObjectURL(new Blob([bytes], {type:item.type}))}
    } catch (error) {
      if (request === revision) mediaError = String(error)
    } finally { if (request === revision) loading = false }
  }
  function hasPreview(type:string) { return type === 'image/png' || type === 'video/webm' }
</script>

{#snippet attachment(item:QaRunAttachment, prominent = false)}
  {#if hasPreview(item.type)}
    <button class="button" class:video-action={prominent && item.type === 'video/webm'}
      aria-pressed={media?.source === item.source} disabled={loading} onclick={() => preview(item)}>
      <Icon name={item.type === 'video/webm' ? 'video' : 'screenshot'} size={14} />{item.name}
    </button>
  {:else}
    <span class="workspace-help">{item.name} (в отчёте Allure)</span>
  {/if}
{/snippet}

{#snippet stepList(steps:QaRunStep[])}
  <ol>{#each steps as step}
    <li><span class:failed={isFailure(step.status ?? '')}>{step.name}</span>
      {#if step.status}<small>{runStatus(step.status)}</small>{/if}
      {#each step.attachments ?? [] as item}{@render attachment(item)}{/each}
      {#if step.steps?.length}{@render stepList(step.steps)}{/if}
    </li>
  {/each}</ol>
{/snippet}

<div class="run-overview">
  <p role="status">{detail.tests.length ? summary : 'Для этого прогона нет результатов тестов.'}</p>
  {#if detail.tests.some(test => isFailure(test.status))}
    <label class="fail-filter"><input type="checkbox" bind:checked={failuresOnly} onchange={resetMedia} /> Только упавшие</label>
  {/if}
</div>
{#if detail.tests.length}
  <div class="run-grid">
    <ul class="run-tests" aria-label="Тесты выбранного прогона">
      {#each visible as test (test.id)}
        <li><button type="button" class="test" class:chosen={current?.id===test.id}
          aria-pressed={current?.id===test.id} onclick={() => choose(test.id)}>
          <span>{test.name}</span><strong class:failed={isFailure(test.status)}>{runStatus(test.status)}</strong>
        </button></li>
      {/each}
    </ul>
    {#if current}
      {#key current.id}
        <section class="test-detail" aria-label="Подробности теста">
          <div class="detail-heading">
            <h3>{current.name}</h3>
            <div class="detail-meta">
              <strong class="status-tag" class:failed={isFailure(current.status)}>{runStatus(current.status)}</strong>
              {#if current.durationMs !== null && current.durationMs !== undefined}
                <span>{(current.durationMs / 1000).toLocaleString('ru', {maximumFractionDigits:2})} с</span>
              {/if}
            </div>
          </div>
          {#if explanation}
            <div class="run-reason failure-reason">
              <h4>Причина падения</h4>
              <p>{explanation.reason}</p>
              <p class="next-step">{explanation.next}</p>
            </div>
          {/if}
          {#if current.attachments.length || media || mediaError || loading}
            <section class="evidence" aria-label="Вложения теста">
              <div class="media-actions">
                {#each current.attachments as item}{@render attachment(item, true)}{/each}
              </div>
              {#if loading}<p class="workspace-help" role="status">Загружаю вложение…</p>{/if}
              {#if mediaError}<p class="failed" role="status">{mediaError}</p>{/if}
              {#if media?.type === 'image/png'}<img src={media.url} alt={media.name} />
              {:else if media?.type === 'video/webm'}
                <!-- svelte-ignore a11y_media_has_caption: Playwright recordings have no audio -->
                <video src={media.url} controls muted aria-label={media.name}></video>
              {/if}
            </section>
          {/if}
          {#if current.steps.length}
            <details class="test-steps" open><summary>Шаги теста ({current.steps.length})</summary>{@render stepList(current.steps)}</details>
          {/if}
          {#if current.before.length || current.after.length || diagnostics.length}
            <section class="diagnostics" aria-label="Диагностика">
              <h4>Диагностика</h4>
              {#if current.before.length}<details><summary>Предусловия ({current.before.length})</summary>{@render stepList(current.before)}</details>{/if}
              {#if current.after.length}<details><summary>Постусловия ({current.after.length})</summary>{@render stepList(current.after)}</details>{/if}
              {#if diagnostics.length}
                <details><summary>Технические детали ошибки</summary>
                  {#each diagnostics as diagnostic}<pre>{diagnostic}</pre>{/each}
                </details>
              {/if}
            </section>
          {/if}
        </section>
      {/key}
    {/if}
  </div>
{/if}
{#if detail.output && (!detail.tests.length || detail.tests.some(test => test.status === 'not_run'))}
  <details class="run-log"><summary>Журнал запуска</summary><pre>{detail.output}</pre></details>
{/if}

<style>
  .run-overview { display:flex; gap:12px; align-items:center; flex-wrap:wrap; margin:9px 0; }
  .run-overview p,.fail-filter { color:var(--muted); font-size:12px; }
  .fail-filter,.media-actions { display:flex; align-items:center; gap:6px; flex-wrap:wrap; }
  .fail-filter input { accent-color:var(--accent); }
  .run-grid { display:grid; grid-template-columns:minmax(145px, .7fr) minmax(0, 1fr); gap:8px; align-items:start; }
  .run-tests { list-style:none; margin:0; padding:0; display:grid; gap:4px; }
  .test { width:100%; min-width:0; min-height:32px; border:1px solid var(--border); border-radius:var(--card-radius);
    background:var(--surface); display:flex; align-items:center; justify-content:space-between; gap:7px; padding:5px 8px; cursor:pointer; text-align:left; font-size:12px; }
  .test span { overflow-wrap:anywhere; }
  .test strong { color:var(--muted); font-weight:600; white-space:nowrap; }
  .test:hover,.test.chosen { background:var(--selected); }
  .test-detail { min-width:0; border:1px solid var(--border); padding:10px; border-radius:var(--card-radius); background:var(--surface); }
  h3,h4,p { margin:0; overflow-wrap:anywhere; } h3 { font-size:13px; }
  .detail-heading,.detail-meta { display:flex; flex-wrap:wrap; align-items:center; gap:7px; }
  .detail-heading { justify-content:space-between; }
  .detail-meta { font-size:12px; color:var(--muted); }
  .status-tag { padding:2px 6px; border-radius:var(--control-radius); background:var(--raised); font-weight:600; }
  .status-tag.failed,.failure-reason,.video-action {
    background:color-mix(in srgb,var(--danger) 9%,var(--surface));
  }
  .run-reason { margin-top:9px; padding:7px 9px; border-radius:var(--control-radius); }
  .failure-reason { border-inline-start:2px solid var(--danger); }
  h4 { font-size:12px; font-weight:600; }
  .evidence { margin-top:10px; }
  .media-actions .video-action { color:var(--danger); border-color:color-mix(in srgb,var(--danger) 43%,var(--border)); }
  .media-actions .video-action:hover,.media-actions .video-action[aria-pressed=true] {
    background:color-mix(in srgb,var(--danger) 18%,var(--surface));
  }
  .diagnostics { border-top:1px solid var(--border); margin-top:12px; padding-top:9px; }
  .diagnostics h4 { color:var(--muted); }
  .diagnostics details summary { padding:3px 0; }
  .test-detail p,summary,ol,pre { font-size:12px; }
  .test-detail p { margin-top:4px; }
  .failed,.test strong.failed { color:var(--danger); }
  .next-step { color:var(--muted); }
  pre { white-space:pre-wrap; overflow-wrap:anywhere; }
  details,img,video { margin-top:8px; }
  summary { cursor:pointer; }
  ol { padding-left:19px; margin:5px 0; } ol li { margin:4px 0; }
  small { color:var(--muted); margin-left:6px; }
  img,video { display:block; max-width:100%; max-height:430px; border-radius:var(--control-radius); }
  @media(max-width:850px) { .run-grid { grid-template-columns:1fr; } }
</style>
