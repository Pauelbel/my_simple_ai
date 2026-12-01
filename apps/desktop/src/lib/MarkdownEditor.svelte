<script lang="ts">
  import { onMount } from 'svelte'
  import { on } from 'svelte/events'
  import { languages } from '@codemirror/language-data'
  import { CrepeBuilder } from '@milkdown/crepe/builder'
  import { blockEdit } from '@milkdown/crepe/feature/block-edit'
  import { codeMirror } from '@milkdown/crepe/feature/code-mirror'
  import { cursor } from '@milkdown/crepe/feature/cursor'
  import { imageBlock } from '@milkdown/crepe/feature/image-block'
  import { linkTooltip } from '@milkdown/crepe/feature/link-tooltip'
  import { listItem } from '@milkdown/crepe/feature/list-item'
  import { placeholder } from '@milkdown/crepe/feature/placeholder'
  import { table } from '@milkdown/crepe/feature/table'
  import { toolbar } from '@milkdown/crepe/feature/toolbar'
  import { topBar } from '@milkdown/crepe/feature/top-bar'
  import { editorViewOptionsCtx } from '@milkdown/kit/core'
  import { Plugin, PluginKey, TextSelection } from '@milkdown/kit/prose/state'
  import { Decoration, DecorationSet, type EditorView } from '@milkdown/kit/prose/view'
  import { $prose as prosePlugin } from '@milkdown/kit/utils'
  import './markdown-editor.css'
  import { codeHighlight } from './code-highlight'
  import { labelEditorControls, labelTopBarIcon } from './editor-labels'

  const removableBlocks = new Set([
    'blockquote', 'code_block', 'bullet_list', 'ordered_list', 'table', 'image-block', 'hr',
  ])

  const blockToRemove = new PluginKey<{ from: number; to: number } | null>('noteBlockToRemove')
  const showPendingRemoval = prosePlugin(() => new Plugin({
    key: blockToRemove,
    state: {
      init: () => null,
      apply: (transaction) => transaction.getMeta(blockToRemove) ?? null,
    },
    props: {
      decorations(state) {
        const block = blockToRemove.getState(state)
        return block ? DecorationSet.create(state.doc, [
          Decoration.node(block.from, block.to, { class: 'note-block-to-remove' }),
        ]) : null
      },
    },
  }))

  function clearPendingRemoval(view: EditorView) {
    if (blockToRemove.getState(view.state)) {
      view.dispatch(view.state.tr.setMeta(blockToRemove, null))
    }
  }

  function selectPreviousBlock(view: EditorView, event: KeyboardEvent): boolean {
    const { state } = view
    const pending = blockToRemove.getState(state)
    if (event.key !== 'Backspace' || event.isComposing || event.ctrlKey
      || event.metaKey || event.altKey || event.shiftKey) {
      clearPendingRemoval(view)
      return false
    }
    if (!(event.target instanceof Element) || event.target.closest('[contenteditable]') !== view.dom) return false
    const cursor = state.selection instanceof TextSelection ? state.selection.$cursor : null
    if (!cursor || cursor.depth !== 1 || cursor.parentOffset !== 0
      || cursor.parent.type.name !== 'paragraph') return false
    const before = state.doc.resolve(cursor.before())
    const block = before.nodeBefore
    if (!block || !removableBlocks.has(block.type.name)) return false

    // Keep focus in the paragraph. CodeMirror takes focus on a ProseMirror node selection.
    if (event.repeat) return true
    const from = before.pos - block.nodeSize
    const to = before.pos
    const transaction = pending?.from === from && pending.to === to
      ? state.tr.delete(from, to)
      : state.tr.setMeta(blockToRemove, { from, to })
    view.dispatch(transaction.scrollIntoView())
    return true
  }

  let {
    value,
    fontSize,
    onChange,
    onZoom,
  }: {
    value: string
    fontSize: number
    onChange: (markdown: string) => void
    onZoom: (increase: boolean) => void
  } = $props()

  let shell: HTMLDivElement
  let root: HTMLDivElement
  let editor: CrepeBuilder | undefined
  let initialMarkdown: string
  let initialSerialization: string
  let notice = $state('')
  let failed = $state(false)
  let noticeTimer: ReturnType<typeof setTimeout> | undefined

  export function readMarkdown(): string | undefined {
    if (!editor) return undefined
    const serialized = editor.getMarkdown()
    return serialized === initialSerialization ? initialMarkdown : serialized
  }

  function showNotice(message: string) {
    notice = message
    clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => { notice = '' }, 1800)
  }

  function keepScrollPosition() {
    let width = root.clientWidth
    let anchor: { range: Range; offset: number } | undefined

    function readingPosition() {
      const content = root.querySelector('.ProseMirror')
      if (!content) return
      const bounds = content.getBoundingClientRect()
      const viewport = shell.getBoundingClientRect()
      const toolbar = root.querySelector('.milkdown-top-bar')?.getBoundingClientRect()
      const top = Math.max(viewport.top, toolbar?.bottom ?? viewport.top)
      const left = bounds.left + parseFloat(getComputedStyle(content).paddingLeft)
      return { content, top, left }
    }

    function remember() {
      if (root.clientWidth !== width || shell.scrollTop === 0) {
        if (shell.scrollTop === 0) anchor = undefined
        return
      }
      const position = readingPosition()
      const range = position && document.caretRangeFromPoint(position.left + 2, position.top + 2)
      anchor = range && position.content.contains(range.startContainer) && range.getClientRects().length
        ? { range, offset: range.getBoundingClientRect().top - position.top }
        : undefined
    }

    const stopScrollListener = on(shell, 'scroll', remember, { passive: true })
    const observer = new ResizeObserver(() => {
      const nextWidth = root.clientWidth
      if (!nextWidth || width === nextWidth) return
      width = nextWidth
      const position = readingPosition()
      if (anchor && position?.content.contains(anchor.range.startContainer) && anchor.range.getClientRects().length) {
        const shift = anchor.range.getBoundingClientRect().top - position.top - anchor.offset
        if (Math.abs(shift) >= 1) shell.scrollTop += shift
      }
      remember()
    })
    observer.observe(root, { box: 'border-box' })
    return () => {
      stopScrollListener()
      observer.disconnect()
    }
  }

  onMount(() => {
    const stopKeepingScrollPosition = keepScrollPosition()
    const stopWheelListener = on(shell, 'wheel', (event) => {
      if (!event.ctrlKey || event.altKey || event.metaKey || event.deltaY === 0) return
      event.preventDefault()
      onZoom(event.deltaY < 0)
    }, { passive: false, capture: true })
    let disposed = false
    initialMarkdown = value
    const stopLabeling = labelEditorControls(root)
    const crepe = new CrepeBuilder({ root, defaultValue: initialMarkdown })
      .addFeature(cursor)
      .addFeature(listItem)
      .addFeature(linkTooltip, {
        inputPlaceholder: 'Адрес ссылки',
        onCopyLink: () => { if (!disposed) showNotice('Ссылка скопирована') },
      })
      .addFeature(imageBlock, {
        inlineUploadButton: 'Выбрать файл',
        inlineUploadPlaceholderText: 'или вставить ссылку',
        blockUploadButton: 'Выбрать файл',
        blockUploadPlaceholderText: 'или вставить ссылку',
        blockConfirmButton: 'Вставить',
        blockCaptionPlaceholderText: 'Подпись к изображению',
      })
      .addFeature(blockEdit)
      .addFeature(placeholder, { text: 'Начните писать…', mode: 'block' })
      .addFeature(toolbar, {
        boldLabel: 'Полужирный',
        italicLabel: 'Курсив',
        strikethroughLabel: 'Зачёркнутый',
        codeLabel: 'Код в строке',
        linkLabel: 'Ссылка',
      })
      .addFeature(codeMirror, {
        languages,
        theme: codeHighlight,
        copyText: 'Копировать',
        onCopy: () => { if (!disposed) showNotice('Код скопирован') },
        searchPlaceholder: 'Поиск языка',
        noResultText: 'Язык не найден',
      })
      .addFeature(table)
      .addFeature(topBar, {
        buildTopBar: (builder) => {
          for (const group of builder.build()) {
            for (const item of group.items) item.icon = labelTopBarIcon(item.key, item.icon)
          }
        },
        headingOptions: [
          { label: 'Текст', level: null },
          ...([1, 2, 3, 4, 5, 6] as const).map((level) => ({
            label: `Заголовок ${level}`, level,
          })),
        ],
      })
    crepe.editor.use(showPendingRemoval).config((ctx) => {
      ctx.update(editorViewOptionsCtx, (options) => ({
        ...options,
        handleKeyDown: (view, event) => selectPreviousBlock(view, event)
          || options.handleKeyDown?.(view, event) || false,
        handleDOMEvents: {
          ...options.handleDOMEvents,
          pointerdown(view, event) {
            clearPendingRemoval(view)
            return options.handleDOMEvents?.pointerdown?.(view, event) ?? false
          },
          blur(view, event) {
            clearPendingRemoval(view)
            return options.handleDOMEvents?.blur?.(view, event) ?? false
          },
        },
      }))
    })
    crepe.on((listener) => {
      listener.markdownUpdated((_ctx, markdown, previous) => {
        if (editor && markdown !== previous) {
          onChange(markdown === initialSerialization ? initialMarkdown : markdown)
        }
      })
    })
    const creation = crepe.create().then(() => {
      if (disposed) return
      initialSerialization = crepe.getMarkdown()
      editor = crepe
    }).catch(() => {
      if (!disposed) failed = true
    })
    return () => {
      stopWheelListener()
      stopKeepingScrollPosition()
      stopLabeling()
      disposed = true
      editor = undefined
      clearTimeout(noticeTimer)
      void creation.then(() => crepe.destroy())
    }
  })
</script>

<div class="editor-shell" bind:this={shell} style:--note-font-size={`${fontSize}px`}>
  <div class="editor-mount" bind:this={root}></div>
  {#if failed}<div class="editor-feedback" role="alert">Не удалось открыть редактор заметки.</div>{/if}
  <div class="editor-feedback" class:visible={notice} role="status">{notice}</div>
</div>
