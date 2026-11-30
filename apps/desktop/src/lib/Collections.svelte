<script lang="ts">
  import { onMount, tick } from 'svelte'
  import DeleteDialog from './DeleteDialog.svelte'
  import FieldFrame from './FieldFrame.svelte'
  import Icon from './Icon.svelte'
  import PanelDivider from './PanelDivider.svelte'
  import { getNotesRoot, type NoteSummary } from './bridge'
  import { collectionsStorageKey, type Collection, type Column, type Row } from './collections-storage'
  type TableItem = { kind: 'row' | 'column'; id: string; label: string }

  let { notes, onOpenNote }: { notes: NoteSummary[]; onOpenNote: (path: string) => void } = $props()
  let collections = $state<Collection[]>([])
  let storageKey = $state('')
  let selected = $state('')
  let message = $state('')
  let collectionName = $state('')
  let creatingCollection = $state(false)
  let collectionInput = $state<HTMLInputElement>()
  let newCollectionButton = $state<HTMLButtonElement>()
  let sidebarWidth = $state(176)
  let deleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let collectionToDelete = ''
  let itemDialog = $state<ReturnType<typeof DeleteDialog>>()
  let itemToDelete = $state<TableItem>()
  let itemMenu = $state<{ item: TableItem; x: number; y: number }>()
  let itemMenuButton = $state<HTMLButtonElement>()
  let itemMenuAnchor: HTMLElement | undefined
  let columnName = $state('')
  let columnType = $state<Column['type']>('text')
  let searchOpen = $state(false)
  let searchInput = $state<HTMLInputElement>()
  let searchButton = $state<HTMLButtonElement>()
  let editingColumn = $state('')
  let columnInput = $state<HTMLInputElement>()
  let resizingWidths = $state<Record<string, number>>({})
  let resizeStartWidths: Record<string, number> | undefined
  let gridWidth = $state(0)
  const minColumnWidth = 120
  let query = $state('')
  let sortBy = $state('')
  let active = $derived(collections.find((collection) => collection.id === selected))
  let rowNumberWidth = $derived(Math.max(32, String(active?.rows.length ?? 0).length * 7 + 8))
  let fittedWidths = $derived.by(() => {
    const columns = active?.columns ?? []
    const available = Math.max(0, gridWidth - rowNumberWidth - columns.length * minColumnWidth)
    const weights = columns.map((column) => Math.max(0, (column.width ?? 180) - minColumnWidth))
    const total = weights.reduce((sum, weight) => sum + weight, 0)
    let used = 0
    return Object.fromEntries(columns.map((column, index) => {
      const extra = index === columns.length - 1 ? available - used
        : Math.floor(available * (total ? weights[index] / total : 1 / columns.length))
      used += extra
      return [column.id, minColumnWidth + extra]
    }))
  })
  let maxColumnWidth = $derived(Math.max(minColumnWidth, gridWidth - rowNumberWidth - ((active?.columns.length ?? 1) - 1) * minColumnWidth))
  let noteTitles = $derived(new Map(notes.map((note) => [note.path, note.title])))
  let visibleRows = $derived.by(() => {
    if (!active) return []
    const label = (row: Row, id: string) => {
      const value = row.cells[id] ?? ''
      return active?.columns.find((column) => column.id === id)?.type === 'note'
        ? noteTitles.get(value) ?? value
        : value
    }
    const term = query.trim().toLocaleLowerCase()
    const rows = active.rows.filter((row) => !term || active?.columns.some((column) => label(row, column.id).toLocaleLowerCase().includes(term)))
    if (sortBy) {
      const numeric = active.columns.find((column) => column.id === sortBy)?.type === 'number'
      rows.sort((a, b) => {
        const left = label(a, sortBy)
        const right = label(b, sortBy)
        if (!left || !right) return Number(!left) - Number(!right)
        return numeric ? Number(left) - Number(right) : left.localeCompare(right, 'ru', { numeric: true })
      })
    }
    return rows
  })

  onMount(() => {
    let disposed = false
    void getNotesRoot().then((root) => {
      if (disposed) return
      const key = collectionsStorageKey(root)
      const stored = localStorage.getItem(key)
      collections = stored ? JSON.parse(stored) as Collection[] : []
      storageKey = key
      select(collections[0]?.id ?? '')
    }).catch(() => { message = 'Не удалось загрузить коллекции.' })
    return () => { disposed = true }
  })

  function save(next: Collection[]) {
    try {
      localStorage.setItem(storageKey, JSON.stringify(next))
      collections = next
      message = ''
      return true
    } catch {
      message = 'Не удалось сохранить изменения коллекции.'
      return false
    }
  }

  function select(id: string) {
    itemMenu = undefined
    selected = id
    searchOpen = false
    editingColumn = ''
    resizingWidths = {}
    resizeStartWidths = undefined
    columnName = ''
    query = ''
    sortBy = ''
  }

  function update(next: Collection) {
    return save(collections.map((collection) => collection.id === next.id ? next : collection))
  }

  async function toggleNewCollection() {
    if (creatingCollection) {
      addCollection(true)
      return
    }
    creatingCollection = true
    await tick()
    collectionInput?.focus()
  }

  function addCollection(closeIfEmpty = false) {
    if (!creatingCollection) return
    const name = collectionName.trim()
    if (!name) {
      if (closeIfEmpty) closeCollectionInput()
      return
    }
    const collection: Collection = {
      id: crypto.randomUUID(), name,
      columns: [{ id: crypto.randomUUID(), name: 'Название', type: 'text' }],
      rows: [],
    }
    if (save([...collections, collection])) {
      closeCollectionInput()
      select(collection.id)
    }
  }

  function closeCollectionInput() {
    creatingCollection = false
    collectionName = ''
  }

  function addColumn() {
    if (!active) return
    const column: Column = { id: crypto.randomUUID(), name: '', type: 'text' }
    if (update({ ...active, columns: [...active.columns, column] })) void editColumn(column)
  }

  async function editColumn(column: Column) {
    editingColumn = column.id
    columnName = column.name
    columnType = column.type
    await tick()
    columnInput?.focus()
    columnInput?.select()
  }

  function saveColumn(column: Column) {
    if (!active || editingColumn !== column.id) return
    const name = columnName.trim()
    if (name === column.name && columnType === column.type) {
      editingColumn = ''
      return
    }
    const columns = active.columns.map((item) => item.id === column.id ? { ...item, name, type: columnType } : item)
    if (update({ ...active, columns })) editingColumn = ''
  }

  function columnWidth(column: Column) {
    return resizingWidths[column.id] ?? fittedWidths[column.id] ?? minColumnWidth
  }

  let columnEdges = $derived.by(() => {
    let offset = rowNumberWidth
    return (active?.columns ?? []).map((column) => {
      offset += columnWidth(column)
      return offset
    })
  })

  function resizeColumn(id: string, width: number) {
    if (!active) return
    resizeStartWidths ??= { ...fittedWidths }
    const next = { ...resizeStartWidths }
    let change = width - next[id]
    const index = active.columns.findIndex((column) => column.id === id)
    const neighbors = [...active.columns.slice(index + 1), ...active.columns.slice(0, index).reverse()]
    for (const column of neighbors) {
      if (change === 0) break
      const offset = Math.min(change, next[column.id] - minColumnWidth)
      next[column.id] -= offset
      next[id] += offset
      change -= offset
    }
    resizingWidths = next
  }

  function saveColumnWidth(id: string, width: number) {
    if (active && resizingWidths[id] !== undefined) {
      const columns = active.columns.map((column) => ({
        ...column,
        width: column.id === id ? width : columnWidth(column),
      }))
      update({ ...active, columns })
    }
    resizingWidths = {}
    resizeStartWidths = undefined
  }

  function askToDeleteCollection(collection: Collection) {
    collectionToDelete = collection.id
    void deleteDialog?.open(`Таблица «${collection.name}» и её записи будут удалены. Связанные заметки останутся в библиотеке.`)
  }

  function deleteCollection() {
    const index = collections.findIndex((collection) => collection.id === collectionToDelete)
    if (index < 0) return
    const remaining = collections.filter((_, position) => position !== index)
    if (!save(remaining)) throw new Error(message)
    if (selected === collectionToDelete) select(remaining[index]?.id ?? remaining[index - 1]?.id ?? '')
  }

  async function openItemMenu(event: MouseEvent | KeyboardEvent, item: TableItem) {
    event.preventDefault()
    const trigger = event.currentTarget as HTMLElement
    itemMenuAnchor = trigger.querySelector<HTMLElement>('.column-title, .column-editor input') ?? trigger
    const bounds = itemMenuAnchor.getBoundingClientRect()
    const x = event instanceof MouseEvent && event.clientX ? event.clientX : bounds.left
    const y = event instanceof MouseEvent && event.clientY ? event.clientY : bounds.bottom
    itemMenu = {
      item,
      x: Math.max(4, Math.min(x, window.innerWidth - 184)),
      y: Math.max(4, Math.min(y, window.innerHeight - 44)),
    }
    await tick()
    itemMenuButton?.focus()
  }

  function handleItemMenuKey(event: KeyboardEvent, item: TableItem) {
    if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      void openItemMenu(event, item)
    }
  }

  function closeItemMenu(restoreFocus = false) {
    if (!itemMenu) return
    itemMenu = undefined
    if (restoreFocus) itemMenuAnchor?.focus()
  }

  function askToDeleteItem(item: TableItem) {
    itemToDelete = item
    closeItemMenu(true)
    const description = item.kind === 'row'
      ? `Строка ${item.label} будет удалена вместе со значениями в её ячейках.`
      : `Колонка «${item.label}» будет удалена вместе со значениями во всех её ячейках.`
    void itemDialog?.open(description)
  }

  function deleteTableItem() {
    if (!active || !itemToDelete) return
    const { kind, id } = itemToDelete
    const next = { ...active }
    if (kind === 'row') {
      next.rows = active.rows.filter((row) => row.id !== id)
    } else {
      next.columns = active.columns.filter((column) => column.id !== id)
      next.rows = active.rows.map((row) => {
        const cells = { ...row.cells }
        delete cells[id]
        return { ...row, cells }
      })
    }
    if (!update(next)) throw new Error(message)
    if (kind === 'column' && sortBy === id) sortBy = ''
  }

  async function toggleSearch() {
    searchOpen = !searchOpen
    if (searchOpen) {
      await tick()
      searchInput?.focus()
    } else {
      query = ''
      searchButton?.focus()
    }
  }

  function addRow() {
    if (!active) return
    if (update({ ...active, rows: [...active.rows, { id: crypto.randomUUID(), cells: {} }] })) {
      query = ''
    }
  }

  function changeCell(row: Row, column: Column, input: HTMLInputElement | HTMLSelectElement) {
    if (!active) return
    const rows = active.rows.map((item) => item.id === row.id
      ? { ...item, cells: { ...item.cells, [column.id]: input.value } }
      : item)
    if (!update({ ...active, rows })) input.value = row.cells[column.id] ?? ''
  }

</script>

<svelte:window onpointerdown={(event) => {
  if (itemMenu && event.target instanceof Node && !itemMenuButton?.contains(event.target)) closeItemMenu()
}} onkeydown={(event) => {
  if (itemMenu && event.key === 'Escape') { event.preventDefault(); closeItemMenu(true) }
}} />

<div class="collections" style:--collections-sidebar-width={sidebarWidth + 'px'}>
  <aside class="folder-panel" aria-label="Коллекции">
    <div class="panel-heading">
      <strong>Коллекции</strong>
      <button class="accent-button" title="Новая коллекция" disabled={!storageKey} aria-expanded={creatingCollection}
        bind:this={newCollectionButton} onclick={toggleNewCollection}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#if creatingCollection}
        <form class="new-note-form folder-form" onsubmit={(event) => { event.preventDefault(); addCollection() }}>
          <FieldFrame>
            <input class="collection-name" aria-label="Название коллекции" placeholder="Название" maxlength="80"
              bind:this={collectionInput} bind:value={collectionName} required
              onblur={(event) => { if (event.relatedTarget !== newCollectionButton) addCollection(true) }}
              onkeydown={(event) => {
                if (event.key === 'Escape') {
                  event.preventDefault()
                  closeCollectionInput()
                  newCollectionButton?.focus()
                }
              }} />
          </FieldFrame>
        </form>
      {/if}
      {#each collections as collection (collection.id)}
        <div class="note-row list-item-with-action collection-row" class:active={selected === collection.id}>
          <button class="folder-root" title={collection.name}
            aria-current={selected === collection.id ? 'true' : undefined} onclick={() => select(collection.id)}>
            <Icon name="table" size={17} /><span>{collection.name}</span>
          </button>
          <button type="button" class="list-delete" title="Удалить коллекцию" aria-label={`Удалить коллекцию «${collection.name}»`}
            onclick={() => askToDeleteCollection(collection)}><Icon name="trash" size={14} /></button>
        </div>
      {/each}
    </div>
    <PanelDivider bind:width={sidebarWidth} storageKey="my-simple-ai-collections-sidebar-width"
      label="Ширина панели коллекций" minWidth={134} maxWidth={300} />
  </aside>
  <section class="view" aria-label={active?.name ?? 'Таблица коллекции'}>
    {#if message}<p role="alert">{message}</p>{/if}
    {#if active}
      <div class="document-title">
        <h2 title={active.name}>{active.name}</h2>
      </div>
      <div class="tools table-tools">
        <button class="button primary" onclick={addRow}><Icon name="plus" size={16} />Добавить строку</button>
        <button class="button" onclick={addColumn}>
          <Icon name="plus" size={16} />Добавить колонку
        </button>
        <select class="view-select" aria-label="Сортировка" title="Сортировка" bind:value={sortBy}>
          <option value="">Сортировка</option>
          {#each active.columns as column, index}<option value={column.id}>{column.name || `Колонка ${index + 1}`}</option>{/each}
        </select>
        {#if searchOpen}
          <input class="table-search" type="search" aria-label="Фильтр записей" placeholder="Поиск" bind:this={searchInput} bind:value={query}
            onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); void toggleSearch() } }} />
        {/if}
        <button class="button search-toggle" class:search-expanded={searchOpen} bind:this={searchButton}
          title={searchOpen ? 'Закрыть поиск' : 'Поиск'} aria-label={searchOpen ? 'Закрыть поиск' : 'Поиск'}
          aria-expanded={searchOpen} onclick={toggleSearch}><Icon name="search" size={16} /></button>
      </div>
      <div class="grid" bind:clientWidth={gridWidth} onscroll={() => closeItemMenu()}>
        <div class="table-sheet" style:width={(columnEdges.at(-1) ?? rowNumberWidth) + 'px'}>
          <table>
            <colgroup>
              <col style:width={rowNumberWidth + 'px'} />
              {#each active.columns as column (column.id)}
                <col style:width={columnWidth(column) + 'px'} />
              {/each}
            </colgroup>
            <thead><tr>
              <th scope="col" class="row-number" aria-label="Номер строки">#</th>
              {#each active.columns as column, index (column.id)}
                {@const item = { kind: 'column' as const, id: column.id, label: column.name || `Колонка ${index + 1}` }}
                <th scope="col" class="column-heading" oncontextmenu={(event) => openItemMenu(event, item)}>
                  {#if editingColumn === column.id}
                    <form class="column-editor" onsubmit={(event) => { event.preventDefault(); saveColumn(column) }}
                      onfocusout={(event) => {
                        if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) saveColumn(column)
                      }}>
                      <input aria-label="Название колонки" placeholder="Название" bind:this={columnInput} bind:value={columnName}
                        onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); editingColumn = '' } }} />
                      {#if !active.rows.some((row) => row.cells[column.id])}
                        <select aria-label="Тип колонки" bind:value={columnType}>
                          <option value="text">Текст</option><option value="number">Число</option>
                          <option value="date">Дата</option><option value="note">Заметка</option>
                        </select>
                      {/if}
                    </form>
                  {:else}
                    <button class="column-title" class:untitled={!column.name} title="Редактировать колонку"
                      onclick={() => editColumn(column)} onkeydown={(event) => handleItemMenuKey(event, item)}>{item.label}</button>
                  {/if}
                </th>
              {/each}
            </tr></thead>
            <tbody>
              {#each visibleRows as row, index (row.id)}
                {@const item = { kind: 'row' as const, id: row.id, label: String(index + 1) }}
                <tr>
                  <th scope="row" class="row-number">
                    <button class="row-menu-trigger" aria-label={`Строка ${item.label}`} title="Правый клик — удалить строку"
                      aria-expanded={itemMenu?.item.id === item.id} oncontextmenu={(event) => openItemMenu(event, item)}
                      onkeydown={(event) => handleItemMenuKey(event, item)}
                      onclick={(event) => { if (event.detail === 0) void openItemMenu(event, item) }}>
                      {item.label}
                    </button>
                  </th>
                  {#each active.columns as column, index (column.id)}
                    <td>
                      {#if column.type === 'note'}
                        {@const path = row.cells[column.id] ?? ''}
                        <div class="note-cell">
                          <select aria-label={column.name || `Колонка ${index + 1}`} value={path} onchange={(event) => changeCell(row, column, event.currentTarget)}>
                            <option value="">Без заметки</option>
                            {#if path && !noteTitles.has(path)}<option value={path}>{path}</option>{/if}
                            {#each notes as note (note.path)}<option value={note.path}>{note.title}</option>{/each}
                          </select>
                          {#if noteTitles.has(path)}<button class="button" onclick={() => onOpenNote(path)}>Открыть</button>{/if}
                        </div>
                      {:else}
                        <input aria-label={column.name || `Колонка ${index + 1}`} type={column.type} value={row.cells[column.id] ?? ''}
                          onchange={(event) => changeCell(row, column, event.currentTarget)} />
                      {/if}
                    </td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
          {#if maxColumnWidth > minColumnWidth}
            {#each active.columns.slice(0, -1) as column, index (column.id)}
              <div class="column-boundary" style:left={columnEdges[index] + 'px'}>
                <PanelDivider
                  bind:width={() => columnWidth(column), (width) => resizeColumn(column.id, width)}
                  onCommit={(width) => saveColumnWidth(column.id, width)}
                  label={`Ширина колонки «${column.name || `Колонка ${index + 1}`}»`} minWidth={minColumnWidth} maxWidth={maxColumnWidth} />
              </div>
            {/each}
          {/if}
        </div>
      </div>
      {#if !active.rows.length}<p>Добавьте первую запись.</p>{:else if !visibleRows.length}<p>Совпадений нет.</p>{/if}
    {:else if storageKey}
      <p>Создайте коллекцию, чтобы начать заполнять таблицу.</p>
    {/if}
  </section>
  {#if itemMenu}
    <div class="item-menu" style:left={itemMenu.x + 'px'} style:top={itemMenu.y + 'px'}>
      <button bind:this={itemMenuButton} onclick={() => itemMenu && askToDeleteItem(itemMenu.item)}>
        <Icon name="trash" size={15} /> {itemMenu.item.kind === 'row' ? 'Удалить строку' : 'Удалить колонку'}
      </button>
    </div>
  {/if}
  <DeleteDialog bind:this={itemDialog} heading={itemToDelete?.kind === 'row' ? 'Удалить строку?' : 'Удалить колонку?'} onDelete={deleteTableItem} />
  <DeleteDialog bind:this={deleteDialog} heading="Удалить коллекцию?" onDelete={deleteCollection} />
</div>

<style>
  .collections { min-width: 0; min-height: 0; display: grid; grid-template-columns: var(--collections-sidebar-width) minmax(0, 1fr); }
  .view { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: auto; background: var(--surface-2); }
  .document-title { flex-shrink: 0; }
  .document-title h2 { flex: 1; max-width: none; }
  p { margin: 8px 12px; color: var(--muted); font-size: 12px; }
  .tools, .note-cell { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .tools { flex-shrink: 0; padding: 8px 12px; }
  .tools { --control-height: 28px; }
  .tools .button { min-height: var(--control-height); }
  .tools select, .tools input {
    min-width: 0; height: var(--control-height); padding: 0 7px; border: 1px solid var(--border);
    border-radius: 4px; color: inherit; background: var(--raised); font: inherit; font-size: 12px;
  }
  .view-select, .table-search { width: 114px; }
  .search-toggle { width: var(--control-height); justify-content: center; padding: 0; }
  .table-search, .search-toggle:not(.search-expanded) { margin-inline-start: auto; }
  .collection-name { width: 100%; min-width: 0; }
  .grid { min-height: 60px; min-width: 0; overflow: auto; }
  .table-sheet { position: relative; }
  .column-boundary { position: absolute; inset-block: 0; }
  table { width: 100%; border-collapse: collapse; table-layout: fixed; text-align: left; font-size: 13px; }
  th, td { border-bottom: 1px solid var(--border); }
  th { padding: 8px 12px; color: var(--muted); font-size: 12px; font-weight: 600; }
  thead th + th { border-inline-start: 1px solid var(--border); }
  thead { background: var(--surface); }
  thead th { position: relative; padding: 0; }
  .column-title {
    display: block; width: 100%; min-height: 32px; padding: 4px 12px; text-align: left;
    min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    background: transparent; border: 0; cursor: text;
  }
  .column-title.untitled { font-weight: 400; }
  .row-menu-trigger:is(:hover, :focus-visible, [aria-expanded="true"]) { color: var(--text); background: var(--hover); }
  .row-number { padding: 0; text-align: center; color: var(--muted); border-inline-end: 1px solid var(--border); }
  .row-menu-trigger {
    display: block; width: 100%; min-height: 34px; padding: 0 2px;
    color: var(--muted); background: transparent; border: 0; cursor: context-menu;
    font: inherit; font-variant-numeric: tabular-nums;
  }
  .item-menu {
    position: fixed; z-index: 5; width: 180px; padding: 4px; border-radius: 5px;
    border: 1px solid var(--border); background: var(--raised); box-shadow: var(--popover-shadow);
  }
  .item-menu button {
    display: flex; align-items: center; gap: 7px; width: 100%; min-height: 28px; padding: 4px 7px;
    color: var(--text); background: transparent; border: 0; border-radius: 3px; cursor: pointer; font-size: 12px;
  }
  .item-menu button:is(:hover, :focus-visible) { background: var(--hover); color: var(--danger); }
  .column-editor { display: flex; min-height: 32px; align-items: center; padding-inline: 8px; }
  .column-editor input, .column-editor select {
    min-width: 0; background: transparent; border: 0; color: inherit; font: inherit;
  }
  .column-editor input { width: 100%; flex: 1; padding: 4px; }
  .column-editor select { max-width: 50%; margin-inline-end: 4px; }
  td { padding: 0; }
  td + td { border-inline-start: 1px solid var(--border); }
  td:focus-within { background: var(--selected); }
  td input, td select {
    display: block; width: 100%; min-width: 0; min-height: 34px;
    padding: 4px 12px; border: 0; outline: 0;
    color: inherit; background: transparent; font: inherit;
  }
  .note-cell { flex-wrap: nowrap; gap: 0; padding-right: 6px; }
  .note-cell select { width: auto; flex: 1; }
  .note-cell .button { border: 0; background: transparent; color: var(--accent); }
  .note-cell .button:hover { background: var(--hover); }
</style>
