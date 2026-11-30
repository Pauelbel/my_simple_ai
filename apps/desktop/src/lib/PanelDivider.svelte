<script lang="ts">
  import { onDestroy, onMount } from 'svelte'

  let { width = $bindable(), storageKey, onCommit, label, minWidth = 148, maxWidth = 360,
    column = false, growLeft = false, readMouse }: {
    width: number
    storageKey?: string
    onCommit?: (width: number) => void
    label: string
    minWidth?: number
    maxWidth?: number
    column?: boolean
    growLeft?: boolean
    readMouse?: () => Promise<{ x: number; down: boolean }>
  } = $props()

  let drag = $state<{ pointerId: number; startX: number; startWidth: number; native: boolean } | null>(null)

  onMount(() => {
    if (!storageKey) return
    try {
      const stored = localStorage.getItem(storageKey)
      if (stored !== null && Number.isFinite(Number(stored))) setWidth(Number(stored))
    } catch {
      // The panel uses its default width when storage is unavailable.
    }
  })

  onDestroy(() => { drag = null })

  function setWidth(value: number) {
    width = Math.round(Math.min(maxWidth, Math.max(minWidth, value)))
  }

  function saveWidth() {
    onCommit?.(width)
    if (!storageKey) return
    try {
      localStorage.setItem(storageKey, String(width))
    } catch {
      // The width still applies to the current window.
    }
  }

  function startResize(event: PointerEvent) {
    if (event.button !== 0 || drag) return
    event.preventDefault()
    const handle = event.currentTarget as HTMLElement
    handle.focus()
    const native = event.pointerType === 'mouse' ? readMouse : undefined
    const pointerId = event.pointerId
    drag = { pointerId, startX: event.clientX, startWidth: width, native: Boolean(native) }
    try {
      handle.setPointerCapture(event.pointerId)
    } catch {
      // Native tracking also works when another WebView owns the pointer.
    }
    if (native) trackMouse(pointerId, native)
  }

  function trackMouse(pointerId: number, read: NonNullable<typeof readMouse>) {
    requestAnimationFrame(async () => {
      if (drag?.pointerId !== pointerId) return
      try {
        const { x, down } = await read()
        if (drag?.pointerId !== pointerId) return
        applyPosition(x)
        if (down) trackMouse(pointerId, read)
        else finishResize()
      } catch {
        if (drag?.pointerId === pointerId) finishResize()
      }
    })
  }

  function applyPosition(x: number) {
    if (!drag) return
    setWidth(drag.startWidth + (growLeft ? drag.startX - x : x - drag.startX))
  }

  function resize(event: PointerEvent) {
    if (drag?.pointerId !== event.pointerId || drag.native) return
    if (event.buttons === 0) {
      finishResize()
      return
    }
    applyPosition(event.clientX)
  }

  function finishResize(event?: PointerEvent) {
    if (!drag || (event && drag.pointerId !== event.pointerId)) return
    drag = null
    saveWidth()
  }

  function fallbackFinish(event?: PointerEvent) {
    if (!drag?.native) finishResize(event)
  }

  function resizeWithKeyboard(event: KeyboardEvent) {
    if (event.key === 'Home') setWidth(minWidth)
    else if (event.key === 'End') setWidth(maxWidth)
    else if (event.key === 'ArrowLeft') setWidth(width + (growLeft ? 12 : -12))
    else if (event.key === 'ArrowRight') setWidth(width + (growLeft ? -12 : 12))
    else return
    event.preventDefault()
    saveWidth()
  }
</script>

<svelte:window onpointermove={resize} onpointerup={fallbackFinish} onpointercancel={fallbackFinish} onblur={() => fallbackFinish()} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (Focusable window splitter.) -->
<div class="resize-handle" class:column class:dragging={drag !== null} role="separator" tabindex="0"
  aria-label={label} aria-orientation="vertical" aria-valuemin={minWidth} aria-valuemax={maxWidth}
  aria-valuenow={width} title={label}
  onpointerdown={startResize} onlostpointercapture={fallbackFinish} onkeydown={resizeWithKeyboard}></div>

<style>
  .resize-handle {
    position: absolute;
    inset-block: 0;
    inset-inline-end: -7px;
    width: 14px;
    cursor: ew-resize;
    touch-action: none;
    z-index: 2;
  }

  .resize-handle.column {
    position: relative;
    inset: auto;
    /* Native WebView2 overlays the browser area, so the hit target extends into the workspace. */
    width: 13px;
    justify-self: end;
  }
  :global(.notes-layout) .resize-handle { outline: none; }
  :global(.notes-layout) .resize-handle:not(:focus-visible)::after { content: none; }
  :global(.notes-layout > .folder-panel) .resize-handle:focus-visible::after {
    inset-inline-start: 7px;
    width: 1px;
  }
  .resize-handle.column::after {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    width: 1px;
    background: var(--border);
  }
  .resize-handle:hover::after, .resize-handle:focus-visible::after, .resize-handle.dragging::after {
    content: '';
    position: absolute;
    inset-block: 0;
    inset-inline-start: 6px;
    width: 2px;
    background: var(--accent);
  }
  .resize-handle.column:hover::after, .resize-handle.column:focus-visible::after, .resize-handle.column.dragging::after {
    inset-inline-start: auto;
    width: 1px;
    background: var(--accent);
  }
</style>
