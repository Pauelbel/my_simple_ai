<script lang="ts">
  import { onMount, untrack } from 'svelte'
  let { label, initial = '', disabled, onCommit, onCancel }: {
    label: string
    initial?: string
    disabled: boolean
    onCommit: (name: string) => Promise<void>
    onCancel: () => void
  } = $props()
  let input: HTMLInputElement
  let value = $state(untrack(() => initial))
  let busy = false
  let cancelled = false
  onMount(() => { input.focus(); input.select() })

  async function commit() {
    if (busy || disabled || cancelled) return
    if (!value.trim()) { onCancel(); return }
    busy = true
    try { await onCommit(value.trim()) } finally { busy = false }
  }
  function onKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      cancelled = true
      onCancel()
    }
  }
</script>

<form class="entry-name-form" onsubmit={event => { event.preventDefault(); void commit() }}>
  <input class="notebook-input" bind:this={input} bind:value aria-label={label} placeholder={label}
    maxlength="80" readonly={disabled} onblur={commit} onkeydown={onKey} />
</form>
