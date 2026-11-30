<script module lang="ts">
  import type { Definition, RootContent } from 'mdast'
  import remarkGfm from 'remark-gfm'
  import remarkParse from 'remark-parse'
  import { unified } from 'unified'

  const parser = unified().use(remarkParse).use(remarkGfm)

  function collectDefinitions(children: readonly RootContent[], definitions = new Map<string, Definition>()) {
    for (const node of children) {
      if (node.type === 'definition' && !definitions.has(node.identifier)) definitions.set(node.identifier, node)
      if ('children' in node) collectDefinitions(node.children, definitions)
    }
    return definitions
  }

  function webUrl(value: string): string | undefined {
    try {
      const url = new URL(value)
      if ((url.protocol === 'https:' || url.protocol === 'http:') && !url.username && !url.password) {
        return url.href
      }
    } catch {
      // There is no base URL for model-generated relative links.
    }
  }
</script>

<script lang="ts">
  let { content, onOpenLink }: {
    content: string
    onOpenLink?: (url: string) => boolean
  } = $props()
  const document = $derived(parser.parse(content))
  const definitions = $derived(collectDefinitions(document.children))
  let linkError = $state('')

  function openLink(url: string) {
    linkError = onOpenLink?.(url) ? '' : 'Не удалось открыть ссылку. Проверьте, есть ли место для новой вкладки.'
  }
</script>

{#snippet nodes(children: readonly RootContent[])}
  {#each children as node}
    {#if node.type === 'text'}{node.value}
    {:else if node.type === 'paragraph'}<p>{@render nodes(node.children)}</p>
    {:else if node.type === 'heading'}
      <svelte:element this={'h' + node.depth}>{@render nodes(node.children)}</svelte:element>
    {:else if node.type === 'strong'}<strong>{@render nodes(node.children)}</strong>
    {:else if node.type === 'emphasis'}<em>{@render nodes(node.children)}</em>
    {:else if node.type === 'delete'}<del>{@render nodes(node.children)}</del>
    {:else if node.type === 'inlineCode'}<code>{node.value}</code>
    {:else if node.type === 'code'}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users can scroll long code lines.) -->
      <pre class="markdown-code" tabindex="0" role="group" aria-label={node.lang ? `Блок кода, ${node.lang}` : 'Блок кода'}><code>{node.value}</code></pre>
    {:else if node.type === 'break'}<br />
    {:else if node.type === 'thematicBreak'}<hr />
    {:else if node.type === 'blockquote'}<blockquote>{@render nodes(node.children)}</blockquote>
    {:else if node.type === 'list'}
      {#if node.ordered}<ol start={node.start ?? undefined}>{@render nodes(node.children)}</ol>
      {:else}<ul>{@render nodes(node.children)}</ul>{/if}
    {:else if node.type === 'listItem'}
      <li>
        {#if node.checked != null}
          <input type="checkbox" checked={node.checked} disabled aria-label={node.checked ? 'Выполнено' : 'Не выполнено'} />
        {/if}
        {@render nodes(node.children)}
      </li>
    {:else if node.type === 'link' || node.type === 'linkReference'}
      {@const link = node.type === 'link' ? node : definitions.get(node.identifier)}
      {@const url = link && webUrl(link.url)}
      {#if url && onOpenLink}
        <button type="button" class="markdown-link" title={url} onclick={() => openLink(url)}>{@render nodes(node.children)}</button>
      {:else}{@render nodes(node.children)}{/if}
    {:else if node.type === 'image' || node.type === 'imageReference'}{node.alt ?? ''}
    {:else if node.type === 'table'}
      {@const [head, ...body] = node.children}
      {#if head}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users can scroll wide tables.) -->
        <div class="markdown-table" tabindex="0" role="group" aria-label="Таблица">
          <table>
            <thead><tr>{#each head.children as cell, index}
              <th scope="col" style:text-align={node.align?.[index] ?? undefined}>{@render nodes(cell.children)}</th>
            {/each}</tr></thead>
            <tbody>{#each body as row}<tr>{#each row.children as cell, index}
              <td style:text-align={node.align?.[index] ?? undefined}>{@render nodes(cell.children)}</td>
            {/each}</tr>{/each}</tbody>
          </table>
        </div>
      {/if}
    {/if}
  {/each}
{/snippet}

<div class="message-markdown">
  {@render nodes(document.children)}
  {#if linkError}<p role="status">{linkError}</p>{/if}
</div>
