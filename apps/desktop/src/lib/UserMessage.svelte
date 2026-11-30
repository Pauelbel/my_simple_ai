<script lang="ts">
  let { content }: { content: string } = $props()
  const characterLimit = 500
  const lineLimit = 6
  const lines = $derived(content.split('\n', lineLimit + 1))
  const collapsible = $derived(content.length > characterLimit || lines.length > lineLimit)
  const preview = $derived(lines.slice(0, lineLimit).join('\n').slice(0, characterLimit)
    .replace(/[\uD800-\uDBFF]$/, '').trimEnd() + '…')
  let expanded = $state(false)
  const textId = $props.id()
</script>

{#if collapsible}
  <button type="button" class="button disclosure" aria-expanded={expanded} aria-controls={textId}
    onclick={() => expanded = !expanded}>{expanded ? 'Свернуть' : 'Показать полностью'}</button>
{/if}
<div id={textId} class="user-text" class:preview={collapsible && !expanded}>
  {collapsible && !expanded ? preview : content}
</div>

<style>
  .user-text { white-space: pre-wrap; overflow-wrap: anywhere; }
  .user-text.preview { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 6; line-clamp: 6; overflow: hidden; }
  .button.disclosure { margin: 2px 0 6px; min-height: 24px; padding: 2px 6px; font-size: 12px; }
</style>
