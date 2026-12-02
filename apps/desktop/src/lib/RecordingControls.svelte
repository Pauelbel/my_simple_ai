<script lang="ts">
  import { onMount, onDestroy } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import Icon from './Icon.svelte'

  const preference = 'video-countdown-enabled'
  let delayed = $state(localStorage.getItem(preference) !== 'false')
  const clickPreference = 'video-highlight-clicks'
  let showClicks = $state(localStorage.getItem(clickPreference) === 'true')
  let phase = $state<'ready' | 'countdown' | 'cancelling' | 'starting' | 'recording' | 'stopping' | 'saved'>('ready')
  let remaining = $state(3)
  let seconds = $state(0)
  let failure = $state('')
  let panel: HTMLDivElement
  let ticker: number
  let countdownRun = 0
  let disposed = false
  let canCancel = $derived(phase === 'ready' || phase === 'countdown')
  let timer = $derived(`${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`)

  onMount(() => {
    const bounds = panel.getBoundingClientRect()
    const size = {
      width: Math.ceil(bounds.width * window.devicePixelRatio),
      height: Math.ceil(bounds.height * window.devicePixelRatio),
    }
    void invoke<boolean>('show_recording_controls', { size }).then(saved => {
      clearInterval(ticker)
      if (saved && !disposed) phase = 'saved'
    }).catch(reason => { if (!disposed) failure = String(reason) })
  })
  onDestroy(() => { disposed = true; countdownRun++; clearInterval(ticker) })

  async function begin() {
    phase = 'starting'
    try {
      await invoke('begin_video_recording', { showClicks })
      if (disposed || phase !== 'starting') return
      phase = 'recording'
      const origin = performance.now()
      ticker = window.setInterval(() => { seconds = Math.floor((performance.now() - origin) / 1000) }, 200)
    } catch (reason) {
      if (!disposed) failure = String(reason)
    }
  }

  function showDigit(seconds: number) {
    return invoke('set_recording_countdown', { seconds })
  }

  async function start() {
    if (phase !== 'ready') return
    failure = ''
    if (!delayed) return begin()
    const run = ++countdownRun
    phase = 'countdown'
    remaining = 3
    try {
      for (let digit = 3; digit > 0; digit--) {
        if (run !== countdownRun) return
        await showDigit(digit)
        if (run !== countdownRun) return
        remaining = digit
        await new Promise(resolve => window.setTimeout(resolve, 1000))
      }
      if (run !== countdownRun) return
      await showDigit(0)
      if (run === countdownRun) await begin()
    } catch (reason) {
      if (run !== countdownRun) return
      await showDigit(0).catch(() => {})
      if (run === countdownRun) { failure = String(reason); phase = 'ready' }
    }
  }

  async function stop() {
    clearInterval(ticker)
    if (phase === 'countdown') {
      ++countdownRun
      phase = 'cancelling'
      try { await showDigit(0) }
      catch (reason) { failure = String(reason) }
      if (!disposed) phase = 'ready'
      return
    }
    await finish()
  }

  async function finish() {
    if (phase === 'stopping' || phase === 'saved') return
    ++countdownRun
    clearInterval(ticker)
    phase = 'stopping'
    try { await invoke('stop_video_recording') }
    catch (reason) { if (!disposed) failure = String(reason) }
  }
  function drag(event: PointerEvent) {
    if (event.button === 0) void invoke('drag_recording_controls').catch(() => {})
  }
</script>

<svelte:window onkeydown={e => { if (e.key === 'Escape' && canCancel) void finish() }} />
<div class="panel" bind:this={panel}>
  {#if phase === 'saved'}
    <div class="saved" role="status"><Icon name="check" size={16}/> Запись сохранена</div>
  {:else}
    <div class="row">
      <div class="handle" role="presentation" title="Перетащить панель" onpointerdown={drag}>
        <span class="grip" aria-hidden="true"></span>
        <span class="dot" class:live={phase === 'recording'} aria-hidden="true"></span>
        <span class="time" role="timer" aria-label="Время записи">{phase === 'countdown' ? remaining : timer}</span>
      </div>
      <button class="action" disabled={phase !== 'ready'} onclick={start}>Старт</button>
      <button class="action" disabled={phase !== 'recording' && phase !== 'starting' && phase !== 'countdown'} onclick={stop}>Стоп</button>
    </div>
    <div class="row settings">
      {#if failure}
        <span class="error" role="alert" title={failure}>{failure}</span>
      {:else}
        <div class="options">
          <label><input type="checkbox" checked={delayed} disabled={phase !== 'ready'} onchange={e => {
            delayed = e.currentTarget.checked
            localStorage.setItem(preference, String(delayed))
          }}/>Задержка 3 секунды</label>
          <label><input type="checkbox" checked={showClicks} disabled={phase !== 'ready'} onchange={e => {
            showClicks = e.currentTarget.checked
            localStorage.setItem(clickPreference, String(showClicks))
          }}/>Показывать клики</label>
        </div>
      {/if}
      {#if canCancel || failure}
        <button class="close" title="Закрыть" aria-label="Закрыть панель" onclick={finish}><Icon name="close" size={13}/></button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .panel { width: 228px; min-height: 88px; padding: 5px 6px; border: 1px solid var(--field-border); background: var(--surface); color: var(--text); user-select: none; display: flex; flex-direction: column; justify-content: center; gap: 4px; }
  .row, .handle, label, .saved { display: flex; align-items: center; }
  .row { gap: 5px; }
  .handle { flex: 1; min-width: 0; height: 28px; gap: 6px; cursor: grab; touch-action: none; }
  .handle:active { cursor: grabbing; }
  .grip { width: 7px; height: 14px; flex: none; background: radial-gradient(circle, #aaa 1px, transparent 1.3px) 0 0 / 4px 5px; }
  .dot { width: 7px; height: 7px; flex: none; border-radius: 50%; background: var(--muted); }
  .dot.live { background: #fa6f70; }
  .time { font-size: 13px; font-variant-numeric: tabular-nums; }
  button { color: inherit; border-radius: 4px; cursor: pointer; }
  .action { height: 28px; min-width: 50px; border: 1px solid var(--field-border); background: var(--raised); font-size: 12px; }
  .action:disabled { opacity: .44; cursor: default; }
  button:not(:disabled):hover { background: var(--selected); }
  .settings { justify-content: space-between; align-items: flex-start; min-height: 20px; font-size: 12px; color: var(--muted); }
  .options { display: grid; gap: 4px; }
  label { gap: 5px; }
  input { margin: 0; accent-color: var(--accent); }
  .close { display: grid; place-items: center; width: 22px; height: 20px; padding: 0; border: 0; background: transparent; }
  .saved { justify-content: center; gap: 7px; color: var(--success); font-size: 13px; }
  .error { color: var(--danger); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
