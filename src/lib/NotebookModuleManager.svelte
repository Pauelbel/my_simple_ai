<script lang="ts">
  import { tick } from 'svelte'
  import DeleteDialog from './DeleteDialog.svelte'
  import { decodeModule, maxModuleSize, pluginUpdates, type CatalogPlugin, type InstalledModule, type ModulePackage } from './module-settings'

  let { modules, catalog, catalogStatus, checking, disabled, onInstall, onDisconnect, onDelete, onApply, onRefresh }: {
    modules: readonly InstalledModule[]
    catalog: readonly CatalogPlugin[]
    catalogStatus: string
    checking: boolean
    disabled: boolean
    onApply: (plugin: CatalogPlugin) => void
    onRefresh: () => void
    onInstall: (manifest: ModulePackage) => void
    onDisconnect: (id: string) => void
    onDelete: (id: string) => void
  } = $props()

  let input: HTMLInputElement
  let installButton: HTMLButtonElement
  let candidate = $state<ModulePackage>()
  let error = $state('')
  let reading = $state(false)
  let available = $derived(catalog.filter(plugin => !modules.some(entry => entry.manifest.id === plugin.manifest.id)))
  let disconnected = $derived(modules.filter(entry => !entry.installed))
  let deleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let pendingDeletion = $state<string>()

  function requestDeletion(entry: InstalledModule) {
    if (disabled) return
    pendingDeletion = entry.manifest.id
    void deleteDialog?.open('Плагин «' + entry.manifest.label + '» и его настройки будут удалены. При повторном подключении настройки начнутся с исходных.')
  }

  function confirmDeletion() {
    if (pendingDeletion && !disabled) {
      onDelete(pendingDeletion)
      pendingDeletion = undefined
    }
  }

  function reconnect(entry: InstalledModule) {
    try {
      const current = catalog.find(plugin => plugin.manifest.id === entry.manifest.id)
      if (current && pluginUpdates([{ ...entry, installed: true }], [current]).length) onApply(current)
      else onInstall(entry.manifest)
      error = ''
    } catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }

  let updates = $derived(pluginUpdates(modules, catalog))

  function apply(plugin: CatalogPlugin) {
    try { onApply(plugin); error = '' }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }

  async function inspect(event: Event) {
    const field = event.currentTarget as HTMLInputElement
    const file = field.files?.[0]
    field.value = ''
    if (!file || reading) return
    reading = true
    candidate = undefined
    error = ''
    try {
      if (file.size > maxModuleSize) throw new Error('Описание модуля больше 32 КБ.')
      candidate = decodeModule(await file.text())
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    } finally { reading = false }
  }

  async function install() {
    if (!candidate || disabled) return
    try {
      onInstall(candidate)
      candidate = undefined
      error = ''
      await tick()
      installButton?.focus()
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    }
  }

  function disconnect(id: string) {
    try { onDisconnect(id); error = '' }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }
</script>

<div class="settings-content">
  <section class="settings-card modules-card" aria-labelledby="plugin-catalog-title">
    <div class="module-entry">
      <h2 id="plugin-catalog-title">Каталог плагинов</h2>
      <button type="button" class="button" disabled={disabled || checking}
        onclick={onRefresh}>{checking ? 'Проверяю…' : 'Проверить обновления плагинов'}</button>
    </div>
    {#if catalogStatus}<p role="status">{catalogStatus}</p>{/if}
    {#if error}<p class="status error" role="alert">{error}</p>{/if}
    {#each available as plugin (plugin.manifest.id)}
      <div class="module-entry plugin-row">
        <div>
          <strong>{plugin.manifest.label}</strong> <small>{plugin.version}</small>
          <p>{plugin.manifest.description}</p>
        </div>
        <button type="button" class="button primary" disabled={disabled} onclick={() => apply(plugin)}>Подключить</button>
      </div>
    {:else}
      <p>Нет новых плагинов для подключения.</p>
    {/each}
  </section>

  <section class="settings-card modules-card" aria-labelledby="installed-plugins-title">
    <h2 id="installed-plugins-title">Подключённые плагины</h2>
    {#each modules.filter(entry => entry.installed) as entry (entry.manifest.id)}
      {@const update = updates.find(plugin => plugin.manifest.id === entry.manifest.id)}
      <div class="module-entry plugin-row">
        <div><strong>{entry.manifest.label}</strong>{#if entry.version} <small>{entry.version}</small>{/if}</div>
        <div class="module-actions">
          {#if update}
            <button type="button" class="button primary" disabled={disabled} onclick={() => apply(update)}>Обновить до {update.version}</button>
          {/if}
          <button type="button" class="button" disabled={disabled} onclick={() => disconnect(entry.manifest.id)}>Отключить</button>
          <button type="button" class="button plugin-delete" disabled={disabled} onclick={() => requestDeletion(entry)}>Удалить полностью</button>
        </div>
      </div>
    {:else}
      <p>Нет подключённых плагинов.</p>
    {/each}
  </section>

  {#if disconnected.length}
    <section class="settings-card modules-card" aria-labelledby="disconnected-plugins-title">
      <h2 id="disconnected-plugins-title">Отключённые плагины</h2>
      {#each disconnected as entry (entry.manifest.id)}
        <div class="module-entry plugin-row">
          <div><strong>{entry.manifest.label}</strong>{#if entry.version} <small>{entry.version}</small>{/if}</div>
          <div class="module-actions">
            <button type="button" class="button" disabled={disabled} onclick={() => reconnect(entry)}>Подключить снова</button>
            <button type="button" class="button plugin-delete" disabled={disabled} onclick={() => requestDeletion(entry)}>Удалить полностью</button>
          </div>
        </div>
      {/each}
    </section>
  {/if}
  <DeleteDialog bind:this={deleteDialog} heading="Удалить плагин полностью?" onDelete={confirmDeletion} />

  <details class="settings-card modules-card">
    <summary>Подключение из файла</summary>
    <input hidden type="file" accept=".json,application/json" bind:this={input} onchange={inspect} />
    <button type="button" class="button" bind:this={installButton} disabled={disabled || reading}
      onclick={() => input.click()}>Выбрать файл модуля</button>
    {#if candidate}
      <p><strong>{candidate.label}</strong> · {candidate.description}</p>
      <div class="module-actions">
        <button type="button" class="button primary" disabled={disabled} onclick={install}>Подключить модуль</button>
        <button type="button" class="button" onclick={() => candidate = undefined}>Отмена</button>
      </div>
    {/if}
  </details>
</div>

<style>
  .modules-card + .modules-card { margin-top: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p, small { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; margin: 0; }
  .module-actions, .module-entry { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; justify-content: space-between; }
  .plugin-row { padding-top: 8px; border-top: 1px solid var(--border); }
  .plugin-delete:not(:disabled):is(:hover, :focus-visible) { color: var(--danger); }
  summary { cursor: pointer; font-size: 13px; }
  details[open] > .button { margin: 8px 0; }
</style>