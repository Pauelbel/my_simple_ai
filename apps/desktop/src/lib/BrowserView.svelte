<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { onDestroy, onMount } from 'svelte'

  let { open, suspended, onClose, tabId, currentUrl = $bindable('') }: {
    open: boolean
    suspended: boolean
    onClose: () => void
    tabId: string
    currentUrl: string
  } = $props()

  type Action = { kind: 'navigate'; url: string }
    | { kind: 'back' | 'forward' | 'reload' | 'devtools' | 'status' }
  type BrowserStatus = { url: string; canGoBack: boolean; canGoForward: boolean }

  let slot = $state<HTMLDivElement>()
  let address = $state('')
  let disposed = false
  let restoreUntil = 0
  let canGoBack = $state(false)
  let canGoForward = $state(false)
  let ready = $state(false)
  let busy = $state(false)
  let error = $state('')
  let editing = false
  let layoutKey = 'closed'
  let layoutRunning = false
  let layoutPending = false
  let statusRunning = false
  let generation = 0

  async function syncLayout() {
    if (disposed) return
    if (layoutRunning) {
      layoutPending = true
      return
    }
    const rect = slot?.getBoundingClientRect()
    const scale = window.devicePixelRatio
    const bounds = open && rect?.width && rect.height && !suspended && !document.querySelector('dialog[open]')
      ? {
          x: Math.round(rect.left * scale),
          y: Math.round(rect.top * scale),
          width: Math.round(rect.right * scale) - Math.round(rect.left * scale),
          height: Math.round(rect.bottom * scale) - Math.round(rect.top * scale),
        }
      : null
    const nextKey = open ? JSON.stringify(bounds) : 'closed'
    if (nextKey === layoutKey) return
    layoutKey = nextKey
    layoutRunning = true
    if (!open) generation += 1
    try {
      if (bounds && !ready && currentUrl) restoreUntil = Date.now() + 1800
      await invoke('browser_layout', { tabId, bounds, initialUrl: currentUrl || undefined })
      if (bounds && !disposed) ready = true
    } catch (cause) {
      if (open) error = String(cause)
    } finally {
      layoutRunning = false
      if (disposed) void closeNative()
      else if (layoutPending) {
        layoutPending = false
        void syncLayout()
      }
    }
  }

  async function closeNative() {
    try {
      await invoke('browser_close_tab', { tabId })
    } catch {
      // The native window may already have closed.
    }
  }

  onDestroy(() => {
    disposed = true
    if (!layoutRunning) void closeNative()
  })

  let restoredAddress = false
  $effect(() => {
    if (open && !restoredAddress) {
      address = currentUrl
      restoredAddress = true
    }
  })

  async function run(action: Action) {
    if (!open || !ready || busy || suspended) return
    const passive = action.kind === 'status'
    if (passive && statusRunning) return
    if (passive) statusRunning = true
    else {
      busy = true
      error = ''
      if (action.kind === 'back' || action.kind === 'forward') {
        editing = false
        address = currentUrl
      }
    }
    const version = generation
    try {
      const status = await invoke<BrowserStatus>('browser_action', { tabId, action })
      if (!open || version !== generation || (passive && busy)) return
      const url = status.url === 'about:blank' ? '' : status.url
      if (!url && Date.now() < restoreUntil) return
      if (url !== currentUrl && !editing) address = url
      currentUrl = url
      canGoBack = status.canGoBack
      canGoForward = status.canGoForward
    } catch (cause) {
      if (!passive && open && version === generation) error = String(cause)
    } finally {
      if (passive) statusRunning = false
      else busy = false
    }
  }

  function navigate(event: SubmitEvent) {
    event.preventDefault()
    const input = address.trim()
    if (!input) return
    try {
      const hasScheme = /^[a-z][a-z\d+.-]*:/i.test(input) && !/^[^:/]+:\d+(?:[/?#]|$)/.test(input)
      const url = new URL(hasScheme ? input : `https://${input}`)
      editing = false
      void run({ kind: 'navigate', url: url.href })
    } catch {
      error = 'Некорректный адрес'
    }
  }

  $effect(() => {
    const element = slot
    const observer = new ResizeObserver(() => void syncLayout())
    if (element) observer.observe(element)
    return () => observer.disconnect()
  })

  $effect(() => {
    const hasPageArea = slot !== undefined && !suspended
    if (!open || hasPageArea || layoutKey !== 'closed') queueMicrotask(() => void syncLayout())
  })

  onMount(() => {
    const dialogs = new MutationObserver(() => void syncLayout())
    dialogs.observe(document.body, { subtree: true, attributes: true, attributeFilter: ['open'] })
    const resized = () => void syncLayout()
    window.addEventListener('resize', resized)
    const timer = window.setInterval(() => {
      if (!open) return
      void syncLayout()
      void run({ kind: 'status' })
    }, 350)
    return () => {
      window.clearInterval(timer)
      window.removeEventListener('resize', resized)
      dialogs.disconnect()
    }
  })
</script>

{#if open}
  <aside class="browser" aria-label="Браузер" inert={suspended}>
    <form onsubmit={navigate}>
      <button type="button" disabled={!ready || busy || !canGoBack} onclick={() => run({ kind: 'back' })}
        title="Назад" aria-label="Назад">←</button>
      <button type="button" disabled={!ready || busy || !canGoForward} onclick={() => run({ kind: 'forward' })}
        title="Вперёд" aria-label="Вперёд">→</button>
      <button type="button" disabled={!ready || busy || !currentUrl} onclick={() => run({ kind: 'reload' })}
        title="Обновить страницу" aria-label="Обновить страницу">↻</button>
      <input type="text" aria-label="Адрес страницы" placeholder="Введите адрес" bind:value={address}
        oninput={() => editing = true}
        onkeydown={(event) => {
          if (event.key !== 'Enter' || event.isComposing) return
          event.preventDefault()
          if (ready && !busy && address.trim()) event.currentTarget.form?.requestSubmit()
        }} autocomplete="off" spellcheck="false" />
      <button type="submit" disabled={!ready || busy || !address.trim()}>Открыть</button>
      <button type="button" disabled={!ready || busy || !currentUrl} onclick={() => run({ kind: 'devtools' })}>DevTools</button>
      <button type="button" onclick={onClose} title="Закрыть браузер" aria-label="Закрыть браузер">×</button>
    </form>
    {#if error}<p role="status">{error}</p>{/if}
    <div class="page" bind:this={slot}></div>
  </aside>
{/if}

<style>
  .browser { min-width: 0; min-height: 0; flex: 1; display: flex; flex-direction: column; }
  form { display: flex; align-items: center; gap: 3px; min-height: 34px; padding: 3px 4px; border-bottom: 1px solid var(--border); }
  button { flex: none; min-width: 22px; padding: 3px 4px; border: 0; border-radius: 4px; background: transparent; cursor: pointer; font-size: 12px; }
  button:hover:enabled { background: var(--hover); }
  button:disabled { opacity: .45; cursor: default; }
  input { flex: 1; min-width: 0; height: 25px; padding: 0 6px; border: 1px solid var(--border); border-radius: 4px; background: var(--raised); color: var(--text); font-size: 12px; }
  p { margin: 0; padding: 6px 8px; color: var(--danger); overflow-wrap: anywhere; font-size: 12px; }
  .page { flex: 1; min-height: 0; background: var(--surface-2); }
</style>
