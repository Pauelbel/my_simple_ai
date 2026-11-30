<script lang="ts">
  let { used, limit, usage }: {
    used: number
    limit: number | null
    usage: { input: number | null; output: number | null } | null
  } = $props()

  const tooltipId = $props.id()
  const format = new Intl.NumberFormat('ru-RU')
  let knownLimit = $derived(limit !== null && limit > 0 ? limit : null)
  let percent = $derived(knownLimit === null ? null : used / knownLimit * 100)
  let fillState = $derived(percent === null ? '' : percent > 100 ? 'Лимит превышен'
    : percent === 100 ? 'Контекст заполнен' : percent >= 80 ? 'Контекст почти заполнен' : 'Место в контексте есть')
  let dismissed = $state(false)
</script>

<div class="context"
  class:near={percent !== null && percent >= 80}
  class:full={percent !== null && percent >= 100}>
  <button type="button" aria-label="Заполнение контекста" aria-describedby={tooltipId}
    onpointerenter={() => dismissed = false} onfocus={() => dismissed = false} onclick={() => dismissed = false}
    onkeydown={(event) => { if (event.key === 'Escape') dismissed = true }}>
    <svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true">
      <circle class="track" cx="10" cy="10" r="7.5" fill="none" stroke-width="2" />
      {#if percent === null}
        <text x="10" y="13" text-anchor="middle" fill="currentColor">?</text>
      {:else if percent > 0}
        <circle class="fill" cx="10" cy="10" r="7.5" fill="none" stroke-width="2" pathLength="100"
          stroke-dasharray={`${Math.min(100, percent)} 100`} transform="rotate(-90 10 10)" />
      {/if}
    </svg>
  </button>
  <div class="tooltip" class:dismissed role="tooltip" id={tooltipId}>
    <div class="details">
      <strong>Контекст</strong>
      <span>Использовано ≈ {format.format(used)} ток.</span>
      {#if knownLimit === null || percent === null}
        <span>Лимит неизвестен</span>
      {:else}
        <span>Лимит {format.format(knownLimit)} ток.</span>
        <span>Осталось ≈ {format.format(Math.max(0, knownLimit - used))} ток.</span>
        <span class="fill-state">{fillState} · {format.format(Math.floor(percent * 10) / 10)}%</span>
      {/if}
      <small>Оценка текста истории и черновика без изображений, снимка страницы и шаблона модели.</small>
      {#if usage}
        <small>По данным сервера за последний запрос:
          {#if usage.input !== null}{format.format(usage.input)} вход{/if}
          {#if usage.input !== null && usage.output !== null} · {/if}
          {#if usage.output !== null}{format.format(usage.output)} ответ{/if}
        </small>
      {/if}
    </div>
  </div>
</div>

<style>
  .context { position: relative; flex: none; color: var(--muted); }
  button { display: grid; place-items: center; width: 32px; height: 32px; padding: 0; border: 0; border-radius: 5px; color: inherit; background: transparent; cursor: help; }
  button:hover { background: var(--hover); }
  .track { stroke: var(--muted); opacity: .45; }
  .fill { stroke: var(--accent); }
  .near .fill { stroke: currentColor; }
  .near { color: var(--warning); }
  .full { color: var(--danger); }
  text { font: bold 9px system-ui; }
  .tooltip { position: absolute; z-index: 4; bottom: 100%; right: 0; width: min(225px, calc(100cqi - 14px)); padding-bottom: 5px; visibility: hidden; }
  .context:is(:hover, :focus-within) > .tooltip:not(.dismissed) { visibility: visible; }
  .details { display: grid; gap: 5px; padding: 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text); box-shadow: var(--popover-shadow); font-size: 12px; overflow-wrap: anywhere; }
  .details small { font-size: 11px; color: var(--muted); }
  .near .fill-state { color: var(--warning); }
  .full .fill-state { color: var(--danger); }
</style>
