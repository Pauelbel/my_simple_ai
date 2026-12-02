<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { onMount, tick } from 'svelte'

  type Point = { x: number; y: number }
  type Rectangle = Point & { width: number; height: number }
  let preview = $state('')
  let image = $state<HTMLImageElement>()
  const params = new URLSearchParams(location.search)
  const crop: Rectangle = {
    x: Number(params.get('x')), y: Number(params.get('y')),
    width: Number(params.get('w')), height: Number(params.get('h')),
  }
  let viewportWidth = $state(innerWidth)
  let viewportHeight = $state(innerHeight)
  let desktop = $state<{ width: number; height: number }>()
  const selected = $derived(desktop && {
    x: crop.x * viewportWidth / desktop.width, y: crop.y * viewportHeight / desktop.height,
    width: crop.width * viewportWidth / desktop.width, height: crop.height * viewportHeight / desktop.height,
  })
  let canvas = $state<HTMLCanvasElement>()
  let toolbarWidth = $state(0)
  let toolbarHeight = $state(0)
  let tool = $state<'pencil' | 'arrow'>()
  let pencilWidth = $state(3)
  let arrowThickness = $state(3)
  let arrow = $state<{ id: number; from: Point; to: Point }>()
  let saving = $state(false)
  let message = $state('')
  let stroke: { id: number; point: Point; midpoint: Point } | undefined
  let finishing = false
  let failure = $state('')
  const toolbarX = $derived(selected ? Math.max(8, Math.min(selected.x, viewportWidth - toolbarWidth - 8)) : 8)
  const toolbarY = $derived(selected ? Math.max(8, selected.y - toolbarHeight - 8) : 8)
  const arrowWidth = $derived(canvas && selected ? arrowThickness * canvas.width / selected.width : arrowThickness)
  const arrowPreview = $derived(arrow ? arrowPath(arrow.from, arrow.to, arrowWidth) : '')

  onMount(() => {
    let disposed = false
    void invoke<ArrayBuffer>('screenshot_selection_frame').then(async bytes => {
      if (disposed) return
      preview = URL.createObjectURL(new Blob([bytes], { type: 'image/bmp' }))
      await tick()
      if (!image) throw new Error('Не удалось открыть снимок.')
      await image.decode()
      if (disposed) return
      desktop = { width: image.naturalWidth, height: image.naturalHeight }
      await tick()
      if (!canvas) throw new Error('Редактор недоступен.')
      canvas.width = crop.width
      canvas.height = crop.height
      canvas.getContext('2d')!.drawImage(image, crop.x, crop.y, crop.width, crop.height, 0, 0, crop.width, crop.height)
      canvas.focus({ preventScroll: true })
      await invoke('screenshot_selection_ready', { error: null })
    }).catch(error => {
      if (!disposed) void invoke('screenshot_selection_ready', { error: String(error) })
        .catch(reason => { failure = String(reason) })
    })
    return () => {
      disposed = true
      if (preview) URL.revokeObjectURL(preview)
    }
  })

  async function close() {
    if (finishing) return
    finishing = true
    try {
      await invoke('finish_screenshot_selection')
    } catch (error) {
      failure = String(error)
      finishing = false
    }
  }

  function arrowPath(from: Point, to: Point, width: number) {
    const dx = to.x - from.x
    const dy = to.y - from.y
    const length = Math.hypot(dx, dy)
    if (length < width * 2) return ''
    const head = Math.min(width * 5, length * 0.45)
    const x = dx / length * head
    const y = dy / length * head
    return `M ${from.x} ${from.y} L ${to.x} ${to.y} M ${to.x - x + y * 0.55} ${to.y - y - x * 0.55} L ${to.x} ${to.y} L ${to.x - x - y * 0.55} ${to.y - y + x * 0.55}`
  }

  function canvasPoint(target: HTMLCanvasElement, event: PointerEvent, bounds = target.getBoundingClientRect()): Point {
    return {
      x: (event.clientX - bounds.left) * target.width / bounds.width,
      y: (event.clientY - bounds.top) * target.height / bounds.height,
    }
  }

  function draw(event: PointerEvent, begin = false) {
    const target = canvas
    if (!target || !tool) return
    if (begin) {
      if (event.button !== 0 || stroke || arrow) return
      target.focus({ preventScroll: true })
      target.setPointerCapture(event.pointerId)
    }
    if (tool === 'arrow') {
      if (begin) {
        const from = canvasPoint(target, event)
        arrow = { id: event.pointerId, from, to: from }
      } else if (arrow?.id === event.pointerId) {
        arrow.to = canvasPoint(target, event)
      }
      return
    }
    if (!begin && stroke?.id !== event.pointerId) return
    const bounds = target.getBoundingClientRect()
    const ctx = target.getContext('2d')!
    ctx.fillStyle = ctx.strokeStyle = '#ff2525'
    ctx.lineWidth = pencilWidth * target.width / bounds.width
    ctx.lineCap = 'round'
    ctx.beginPath()
    if (begin) {
      const point = canvasPoint(target, event, bounds)
      ctx.arc(point.x, point.y, ctx.lineWidth / 2, 0, Math.PI * 2)
      ctx.fill()
      stroke = { id: event.pointerId, point, midpoint: point }
      return
    }
    if (!stroke) return
    const samples = event.getCoalescedEvents?.()
    ctx.moveTo(stroke.midpoint.x, stroke.midpoint.y)
    for (const sample of samples?.length ? samples : [event]) {
      const raw = canvasPoint(target, sample, bounds)
      const point = {
        x: stroke.point.x + (raw.x - stroke.point.x) * 0.6,
        y: stroke.point.y + (raw.y - stroke.point.y) * 0.6,
      }
      const midpoint = {
        x: (stroke.point.x + point.x) / 2,
        y: (stroke.point.y + point.y) / 2,
      }
      ctx.quadraticCurveTo(stroke.point.x, stroke.point.y, midpoint.x, midpoint.y)
      stroke.point = point
      stroke.midpoint = midpoint
    }
    ctx.stroke()
  }

  function endStroke(event: PointerEvent) {
    if (!canvas) return
    const ctx = canvas.getContext('2d')!
    if (arrow?.id === event.pointerId) {
      if (event.type === 'pointerup') {
        const path = arrowPath(arrow.from, canvasPoint(canvas, event), arrowWidth)
        if (path) {
          ctx.save()
          ctx.strokeStyle = '#ff2525'
          ctx.lineWidth = arrowWidth
          ctx.lineCap = ctx.lineJoin = 'round'
          ctx.stroke(new Path2D(path))
          ctx.restore()
        }
      }
      arrow = undefined
      return
    }
    if (stroke?.id !== event.pointerId) return
    const end = event.type === 'pointerup' ? canvasPoint(canvas, event) : stroke.point
    ctx.beginPath()
    ctx.moveTo(stroke.midpoint.x, stroke.midpoint.y)
    ctx.quadraticCurveTo(stroke.point.x, stroke.point.y, end.x, end.y)
    ctx.stroke()
    stroke = undefined
  }

  function png(): Promise<Blob> {
    const source = canvas
    if (!source) return Promise.reject(new Error('Снимок недоступен.'))
    return new Promise((resolve, reject) => {
      source.toBlob(blob => blob ? resolve(blob) : reject(new Error('Не удалось создать PNG.')), 'image/png')
    })
  }

  async function save() {
    if (saving) return
    saving = true
    failure = message = ''
    try {
      const bytes = await (await png()).arrayBuffer()
      const name = await invoke<string>('save_screenshot', bytes)
      message = `Сохранено: ${name}`
    } catch (error) {
      failure = String(error)
    } finally {
      saving = false
    }
  }

  async function copy() {
    failure = message = ''
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': png() })])
      message = 'Снимок скопирован.'
    } catch (error) {
      failure = `Не удалось скопировать снимок. ${String(error)}`
    }
  }

  function shortcut(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      void close()
      return
    }
    const copyKey = event.code === 'KeyC' || /^[cс]$/i.test(event.key)
    if (!selected || !event.ctrlKey || event.altKey || event.shiftKey || !copyKey) return
    event.preventDefault()
    if (!event.repeat) void copy()
  }
</script>

<svelte:window onkeydown={shortcut} bind:innerWidth={viewportWidth} bind:innerHeight={viewportHeight} />

<div class="selection-surface">
  {#if preview}<img bind:this={image} src={preview} alt="" draggable="false" />{/if}
  {#if failure && !selected}<div class="editor-status error" role="status">{failure}</div>{/if}
  {#if selected}
    <canvas bind:this={canvas} class:drawing={tool} tabindex="0" aria-label="Редактор снимка"
      style:left={selected.x + 'px'} style:top={selected.y + 'px'}
      style:width={selected.width + 'px'} style:height={selected.height + 'px'}
      onpointerdown={(event) => draw(event, true)} onpointermove={draw}
      onpointerup={endStroke} onpointercancel={endStroke} onlostpointercapture={endStroke}></canvas>
    {#if arrowPreview && canvas}
      <svg class="arrow-preview" aria-hidden="true" viewBox={`0 0 ${canvas.width} ${canvas.height}`} preserveAspectRatio="none"
        style:left={selected.x + 'px'} style:top={selected.y + 'px'}
        style:width={selected.width + 'px'} style:height={selected.height + 'px'}>
        <path d={arrowPreview} fill="none" stroke="#ff2525" stroke-width={arrowWidth} stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    {/if}
    <div class="editor-toolbar" style:left={toolbarX + 'px'} style:top={toolbarY + 'px'}
      bind:clientWidth={toolbarWidth} bind:clientHeight={toolbarHeight}>
      <div class="tool-controls">
        <button type="button" class="button" class:primary={tool === 'pencil'} aria-pressed={tool === 'pencil'}
          onclick={() => tool = tool === 'pencil' ? undefined : 'pencil'}>Карандаш</button>
        <input type="range" min="1" max="12" bind:value={pencilWidth}
          aria-label="Толщина карандаша" title={`Толщина карандаша: ${pencilWidth}`} />
      </div>
      <div class="tool-controls">
        <button type="button" class="button" class:primary={tool === 'arrow'} aria-pressed={tool === 'arrow'}
          onclick={() => tool = tool === 'arrow' ? undefined : 'arrow'}>Стрелка</button>
        <input type="range" min="1" max="12" bind:value={arrowThickness}
          aria-label="Толщина стрелки" title={`Толщина стрелки: ${arrowThickness}`} />
      </div>
      <button type="button" class="button editor-action" disabled={saving} onclick={save}>Сохранить</button>
      <button type="button" class="button editor-action" title="Ctrl+C" onclick={copy}>Копировать</button>
      <span class="editor-status" role="status" class:error={failure}>{failure || message || 'Esc · Закрыть'}</span>
    </div>
  {/if}
</div>

<style>
  .selection-surface { position: fixed; inset: 0; touch-action: none; user-select: none; }
  img { position: absolute; width: 100%; height: 100%; filter: brightness(0.4); pointer-events: none; }
  canvas { position: absolute; display: block; outline: 1px solid white; }
  canvas.drawing { cursor: crosshair; }
  .arrow-preview { position: absolute; pointer-events: none; overflow: hidden; }
  .editor-toolbar { position: absolute; display: grid; grid-template-columns: repeat(4, 88px) minmax(0, auto); gap: 5px; width: max-content; max-width: calc(100vw - 16px); padding: 5px; border: 1px solid #444; border-radius: 7px; background: #202122; }
  .editor-toolbar .button { justify-content: center; }
  .tool-controls { display: grid; gap: 3px; }
  .tool-controls input { width: 100%; max-width: 72px; height: 12px; margin: 0; justify-self: center; accent-color: #ff6262; cursor: ew-resize; }
  .editor-action { height: 100%; min-height: 39px; }
  .editor-status { align-self: center; min-width: 0; margin-inline: 3px; color: #fffb; font-size: 12px; overflow-wrap: anywhere; }
  .editor-status.error { color: #ff9a9a; }
  @media (max-width: 540px) {
    .editor-toolbar { grid-template-columns: repeat(4, minmax(0, 88px)); }
    .editor-status { grid-column: 1 / -1; }
  }
</style>
