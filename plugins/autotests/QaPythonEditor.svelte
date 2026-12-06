<script lang="ts">
  import { onMount } from 'svelte'
  import { EditorView, keymap, lineNumbers, highlightActiveLine } from '@codemirror/view'
  import { Annotation, Transaction } from '@codemirror/state'
  import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
  import { python } from '@codemirror/lang-python'
  import { codeHighlight } from '../../apps/src/lib/code-highlight'

  let { value, onChange, label = 'Python-код' }:
    { value: string; onChange: (value: string) => void; label?: string } = $props()
  let container: HTMLDivElement
  let view = $state.raw<EditorView>()
  const external = Annotation.define<boolean>()

  onMount(() => {
    const editor = new EditorView({
      parent: container, doc: value,
      extensions: [
        EditorView.cspNonce.of(document.querySelector<HTMLScriptElement>('script[nonce]')?.nonce ?? ''),
        lineNumbers(), highlightActiveLine(), history(), python(), codeHighlight,
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorView.contentAttributes.of({ 'aria-label': label, spellcheck: 'false' }),
        EditorView.updateListener.of(update => {
          if (update.docChanged && update.transactions.some(t => !t.annotation(external))) {
            onChange(update.state.doc.toString())
          }
        }),
      ],
    })
    view = editor
    return () => editor.destroy()
  })

  $effect(() => {
    const current = view
    if (!current || current.state.doc.toString() === value) return
    const { anchor, head } = current.state.selection.main
    current.dispatch({
      changes: { from: 0, to: current.state.doc.length, insert: value },
      selection: { anchor: Math.min(anchor, value.length), head: Math.min(head, value.length) },
      annotations: [external.of(true), Transaction.addToHistory.of(false)],
    })
  })
</script>

<div class="python-editor" bind:this={container}></div>

<style>
  .python-editor {
    border: 1px solid var(--border); border-radius: var(--card-radius); overflow:hidden;
  }
  .python-editor :global(.cm-editor) { min-height: 145px; }
  .python-editor :global(.cm-scroller) { max-height: 50vh; font: 12px/1.55 Consolas, monospace; }
  .python-editor :global(.cm-content) { caret-color:currentColor; padding-block:8px; }
  .python-editor :global(.cm-gutters) {
    background:transparent; color:inherit; border-color:var(--border); opacity:.65;
  }
  .python-editor :global(.cm-activeLine), .python-editor :global(.cm-activeLineGutter) {
    background:color-mix(in srgb,var(--accent) 10%,transparent);
  }
  .python-editor :global(.cm-focused) { outline: 1px solid var(--accent); outline-offset:-1px; }
</style>
