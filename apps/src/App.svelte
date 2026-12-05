<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { isTauri } from '@tauri-apps/api/core'
  import { onMount, tick } from 'svelte'
  import NotesSettings from './lib/NotesSettings.svelte'
  import GeneralSettings from './lib/GeneralSettings.svelte'
  import { interfaceFonts, findInterfaceFont } from './lib/interface-fonts'
  import { bundledCatalog, fetchPluginCatalog } from './lib/plugin-catalog'
  import { applyCatalogPlugin, buildSettingsTabs, moduleRegistryKey, pluginUpdates, type CatalogPlugin, readModuleRegistry, registrableModule, type InstalledModule, type ModulePackage } from './lib/module-settings'
  import NotebookModuleManager from './lib/NotebookModuleManager.svelte'
  import PluginFrame from './lib/PluginFrame.svelte'
  import * as release from './lib/release-plugins'
  import Icon from './lib/Icon.svelte'
  import NotebookNameInput from './lib/NotebookNameInput.svelte'
  import DeleteDialog from './lib/DeleteDialog.svelte'
  import PanelDivider from './lib/PanelDivider.svelte'
  import MarkdownEditor from './lib/MarkdownEditor.svelte'
  import {
    checkUpdate, createFolder, createNote, deleteNote, downloadUpdate, getNotesRoot, installUpdate, listLibrary, readNote, saveNote, setNotesRoot,
    moveFolder, relocatePath, renameFolder, renameNote, trashFolder, updatesEnabled, type NoteSummary,
  } from './lib/bridge'

  type Section = 'notes' | 'settings' | `plugin:${string}`
  type FolderDrop = { target: string; position: 'before' | 'inside' | 'after' }

  let section: Section = $state('notes')
  let settingsBusy = $state(false)
  let modules = $state<InstalledModule[]>([])
  const modelsPackageId = 'models'
  const legacyModelsPreviewId = 'models-preview'
  type ModelsPackageHost = typeof import('./lib/dev-models-package')
  let packageHost: ModelsPackageHost | undefined
  let nativeHost: typeof import('./lib/native-models') | undefined
  let nativeLoaded = false
  let nativeMutating = $state(false)
  let nativeOffer = $state<CatalogPlugin>()
  let packageEntries = $state<Awaited<ReturnType<ModelsPackageHost['listModelsPackages']>>>([])
  let modelsPackage = $state<InstalledModule>()
  const releaseBuild = !import.meta.env.DEV && !__MSA_MODELS_CANDIDATE__ && isTauri()
  let releaseModules = $state<InstalledModule[]>([])
  let releaseOffers = $state<CatalogPlugin[]>([])
  let releaseLoaded = false
  let memoryFrame: PluginFrame | undefined = $state()
  let modelEnabled = $derived(releaseModules.some(item => item.manifest.id === 'package:models' && item.installed))
  let memoryEnabled = $derived(releaseModules.some(item => item.manifest.id === 'package:memory' && item.installed))
  let allModules = $derived([...modules, ...releaseModules, ...(modelsPackage ? [modelsPackage] : [])])
  const chatPreviewId = 'chat-preview'
  const memoryPreviewId = 'memory-preview'
  const autotestsPreviewId = 'autotests-preview'

  const previewEntry = (id: string, label: string, description: string): CatalogPlugin => ({
    version: '0.1.0', manifest: { schemaVersion: 1, id, label, description, setting: { label: 'Предпросмотр', default: true } },
  })
  const devEntries = [
    previewEntry(chatPreviewId, 'Чат и навыки (dev)', 'Локальные диалоги и текстовые навыки. Для ответа нужен плагин «Модели».'),
    previewEntry(memoryPreviewId, 'Память (dev)', 'Своя вкладка для просмотра, правки и удаления сохранённых фактов.'),
    previewEntry(autotestsPreviewId, 'Автотесты (dev)', 'Проверка отдельного запуска Playwright на встроенном демо без модели.'),
  ]
  function withDevPreview(items: CatalogPlugin[]) {
    const publicItems = items.filter(item => !item.manifest.id.endsWith('-preview') && item.manifest.id !== modelsPackageId)
    return import.meta.env.DEV ? [...publicItems, ...devEntries] : publicItems
  }
  let legacyCatalog = $state<CatalogPlugin[]>(withDevPreview(bundledCatalog))
  let catalog = $derived([...legacyCatalog,
    ...releaseOffers,
    ...packageEntries.map(entry => packageHost!.asCatalogPlugin(entry)),
    ...(nativeOffer ? [nativeOffer] : []),
  ])
  let catalogStatus = $state('')
  let catalogChecking = $state(false)
  let availablePluginUpdates = $derived(pluginUpdates(allModules, catalog))
  let interfaceFont = $state('system')

  async function refreshCatalog() {
    if (catalogChecking) return
    catalogChecking = true
    try {
      const problems = await Promise.all([
        fetchPluginCatalog().then(items => { legacyCatalog = withDevPreview(items); return '' },
          () => 'Не удалось загрузить каталог с GitHub. Показываю последний доступный список.'),
        import.meta.env.DEV ? import('./lib/dev-models-package').then(refreshModelsPackages, () => 'Не удалось открыть менеджер пакетов.') :
          __MSA_MODELS_CANDIDATE__ && isTauri()
            ? import('./lib/native-models').then(refreshNativeModels, () => 'Не удалось открыть менеджер пакетов.') : releaseBuild ? refreshReleasePackages() : '',
      ])
      catalogStatus = problems.filter(Boolean).join(' ')
    } finally { catalogChecking = false }
  }

  async function refreshReleasePackages() {
    try {
      if (!releaseLoaded) {
        releaseModules = await release.current()
        releaseLoaded = true
      }
      releaseOffers = await release.offers()
      return ''
    } catch (reason) {
      releaseOffers = []
      return String(reason) + ' Откройте каталог и повторите проверку.'
    }
  }

  function rememberPackage(item: InstalledModule) {
    releaseModules = [...releaseModules.filter(entry => entry.manifest.id !== item.manifest.id), item]
  }

  async function refreshModelsPackages(host: ModelsPackageHost) {
    try {
      packageHost = host
      modelsPackage = packageHost.readModelsPackage(localStorage)
    } catch {
      return 'Не удалось прочитать данные пакета «Модели».'
    }
    try {
      packageEntries = await packageHost.listModelsPackages()
      return ''
    } catch (reason) {
      // Never offer new installations from a feed that failed authentication or refresh.
      if (host.githubPluginSource) {
        packageEntries = []
        const detail = reason instanceof Error && !(reason instanceof TypeError) && !(reason instanceof DOMException)
          ? reason.message + ' ' : ''
        return detail + 'Каталог пакетов GitHub недоступен. Уже установленные пакеты доступны.'
      }
      return 'Не удалось загрузить локальный список пакетов. Уже установленные пакеты доступны.'
    }
  }

  async function refreshNativeModels(host: typeof import('./lib/native-models')) {
    nativeHost = host
    if (!nativeLoaded) {
      try { modelsPackage = await host.current(); nativeLoaded = true }
      catch { return 'Не удалось прочитать установленный пакет «Модели». Блокнот остаётся доступен.' }
    }
    try { nativeOffer = await host.offer(); return '' }
    catch (reason) {
      nativeOffer = undefined
      return reason instanceof Error ? reason.message : 'Не удалось обновить каталог пакетов.'
    }
  }

  async function changeNativePackage(action: () => Promise<InstalledModule | undefined>) {
    if (nativeMutating) throw new Error('Дождитесь завершения предыдущей операции с плагином.')
    nativeMutating = true
    try { modelsPackage = await action() }
    finally { nativeMutating = false }
  }

  async function applyAvailablePlugin(plugin: CatalogPlugin) {
    const id = release.releaseId(plugin.manifest.id)
    if (releaseBuild && id) {
      rememberPackage(await release.install(id, plugin.version))
      return
    }
    if (nativeHost && plugin.manifest.id === modelsPackageId) {
      await changeNativePackage(() => nativeHost!.install(plugin.version))
      return
    }
    if (import.meta.env.DEV && plugin.manifest.id === modelsPackageId) {
      const entry = packageEntries.find(item => item.id === modelsPackageId && item.version === plugin.version)
      if (!entry || !packageHost) throw new Error('Версия пакета изменилась. Обновите список плагинов.')
      storeModelsPackage(await packageHost.activateModelsPackage(modelsPackage, entry))
    } else {
      storeModules(applyCatalogPlugin(modules, plugin))
    }
  }

  function storeModelsPackage(next: InstalledModule | undefined) {
    if (!packageHost) throw new Error('Менеджер пакетов ещё не готов.')
    try { packageHost.writeModelsPackage(localStorage, next) }
    catch { throw new Error('Не удалось сохранить данные пакета «Модели». Проверьте доступ к настройкам приложения.') }
    modelsPackage = next
  }

  function changeInterfaceFont(font: string) {
    if (!findInterfaceFont(font)) return
    interfaceFont = font
    try { localStorage.setItem('my-simple-ai.interface-font', font) } catch { /* use for this session */ }
  }
  let moduleError = $state('')
  let settingsTabs = $derived(buildSettingsTabs(allModules))
  let settingsTab = $state('general')
  let enabledModules = $derived(allModules.filter(entry => entry.installed)
    .sort((a, b) => a.manifest.label.localeCompare(b.manifest.label, 'ru') || a.manifest.id.localeCompare(b.manifest.id)))
  let selectedId = $derived.by(() => section === 'settings' ? settingsTab : section.slice('plugin:'.length))
  let selectedModule = $derived(enabledModules.find(entry => entry.manifest.id === selectedId))
  let selectedPackage = $derived(release.releaseId(selectedModule?.manifest.id))
  $effect(() => {
    if (section.startsWith('plugin:') && !selectedModule) section = 'notes'
  })

  function storeModules(next: InstalledModule[]) {
    try { localStorage.setItem(moduleRegistryKey, JSON.stringify(next)) }
    catch { throw new Error('Не удалось сохранить список модулей. Проверьте доступ к настройкам приложения.') }
    modules = next
  }

  function installModule(manifest: ModulePackage) {
    if (!releaseBuild && (manifest.id === modelsPackageId || manifest.id === legacyModelsPreviewId)) {
      throw new Error('Плагин «Модели» подключается только из каталога.')
    }
    storeModules(registrableModule(modules, manifest))
  }

  async function reconnectModule(entry: InstalledModule) {
    const packageId = release.releaseId(entry.manifest.id)
    if (releaseBuild && packageId) { rememberPackage(await release.enable(packageId, true)); return }
    if (nativeHost && entry.manifest.id === modelsPackageId) {
      await changeNativePackage(() => nativeHost!.enable(true))
    } else if (import.meta.env.DEV && entry.manifest.id === modelsPackageId) {
      storeModelsPackage({ ...entry, installed: true })
    } else installModule(entry.manifest)
  }

  async function disconnectModule(id: string) {
    const packageId = release.releaseId(id)
    if (releaseBuild && packageId) {
      rememberPackage(await release.enable(packageId, false))
      if (settingsTab === id) settingsTab = 'plugins'
      return
    }
    if (nativeHost && id === modelsPackageId) {
      await changeNativePackage(() => nativeHost!.enable(false))
    } else if (import.meta.env.DEV && id === modelsPackageId && modelsPackage) {
      storeModelsPackage({ ...modelsPackage, installed: false })
    } else storeModules(modules.map(entry => entry.manifest.id === id ? { ...entry, installed: false } : entry))
    if (settingsTab === id) settingsTab = 'general'
  }

  async function deleteModule(id: string) {
    const packageId = release.releaseId(id)
    if (releaseBuild && packageId) {
      await release.remove(packageId)
      releaseModules = releaseModules.filter(entry => entry.manifest.id !== id)
      if (settingsTab === id) settingsTab = 'plugins'
      return
    }
    if (nativeHost && id === modelsPackageId) {
      await changeNativePackage(async () => { await nativeHost!.remove(); return undefined })
    } else if (import.meta.env.DEV && id === modelsPackageId) {
      if (!packageHost) throw new Error('Менеджер пакетов ещё не готов.')
      localStorage.removeItem(packageHost.modelProfileKey)
      storeModelsPackage(undefined)
    } else storeModules(modules.filter(entry => entry.manifest.id !== id))
    if (import.meta.env.DEV) {
      if (id === chatPreviewId) localStorage.removeItem('my-simple-ai.plugins.chat.v1')
      if (id === memoryPreviewId) localStorage.removeItem('my-simple-ai.plugins.memory.v1')
    }
    if (settingsTab === id) settingsTab = 'plugins'
  }

  function changeModuleValue(id: string, value: boolean) {
    try {
      storeModules(modules.map(entry => entry.manifest.id === id ? { ...entry, value } : entry))
      moduleError = ''
    } catch (error) {
      moduleError = error instanceof Error ? error.message : String(error)
    }
  }

  let noteFolderWidth = $state(176)
  let noteListWidth = $state(200)
  let dark = $state(true)
  let query = $state('')
  let searchOpen = $state(false)
  let searchInput: HTMLInputElement | undefined = $state()
  let searchButton: HTMLButtonElement | undefined = $state()
  let folders: string[] = $state([])
  let selectedFolder = $state('')
  let expandedFolders = $state(new Set<string>())
  let folderOrder = $state<string[]>([])
  let draggedFolder = $state('')
  let dragPreview = $state({ x: 0, y: 0 })
  let folderDrop = $state<FolderDrop>()
  let folderPointer: { id: number; path: string; x: number; y: number; button: HTMLElement } | undefined
  let suppressFolderClick = false
  let libraryRoot = ''
  let notes: NoteSummary[] = $state([])
  let pinnedNotes = $state(new Set<string>())
  let pinnedFolders = $state(new Set<string>())
  let pinsStorageKey = ''
  let activePath = $state('')
  let editorRevision = $state(0)
  let markdown = $state('')
  let savedMarkdown = ''
  let editor: ReturnType<typeof MarkdownEditor> | undefined = $state()
  let openingNote = $state(false)
  let dirty = $state(false)
  let saving = $state(false)
  let pendingSave: Promise<boolean> | undefined
  let saveFailed = $state(false)
  let noteFontSize = $state(16)
  let loading = $state(true)
  let errorMessage = $state('')
  let creating = $state<'folder' | 'note' | null>(null)
  let createBusy = $state(false)
  let deletingNote = $state(false)
  let noteDeleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  type Entry = { kind: 'note' | 'folder'; path: string }
  let pendingDelete = $state<Entry>()
  let editing = $state<(Entry & { title: string }) | null>(null)
  let context = $state<(Entry & { title: string; x: number; y: number; anchor: HTMLElement }) | null>(null)
  let menuEl: HTMLDivElement | undefined = $state()
  let canUpdate = $state(false)
  let updateVersion = $state<string | null>(null)
  let checking = $state(false)
  let downloading = $state(false)
  let updateReady = $state(false)
  let updating = $state(false)
  let updateMessage = $state('')

  const desktop = '__TAURI_INTERNALS__' in window
  let folderNotes = $derived(selectedFolder ? notes.filter((note) => parentPath(note.path) === selectedFolder) : notes)
  let searchTerm = $derived(query.trim().toLocaleLowerCase('ru'))
  let filteredNotes = $derived(folderNotes.filter((note) =>
    `${note.title} ${note.excerpt}`.toLocaleLowerCase('ru').includes(searchTerm),
  ).sort((left, right) => Number(pinnedNotes.has(right.path)) - Number(pinnedNotes.has(left.path))))
  let activeNote = $derived(notes.find((note) => note.path === activePath))
  let navigating = $derived(loading || openingNote || saving || createBusy || deletingNote)

  $effect(() => {
    if (!activePath || !dirty || navigating || updating || saveFailed || markdown === savedMarkdown) return
    const timer = setTimeout(() => { void persist() }, 650)
    return () => clearTimeout(timer)
  })

  let orderedFolders = $derived.by(() => {
    const rank = new Map(folderOrder.map((path, index) => [path, index]))
    return [...folders].sort((a, b) =>
      (rank.get(a) ?? Infinity) - (rank.get(b) ?? Infinity) || a.localeCompare(b, 'ru', { numeric: true }))
  })

  let visibleFolders = $derived.by(() => {
    const children = new Map<string, string[]>()
    for (const path of orderedFolders) {
      const parent = parentPath(path)
      const siblings = children.get(parent)
      if (siblings) siblings.push(path)
      else children.set(parent, [path])
    }
    const rows: { path: string; depth: number; hasChildren: boolean }[] = []
    function append(parent: string, depth: number) {
      const siblings = children.get(parent) ?? []
      for (const path of [...siblings].sort((a, b) => Number(pinnedFolders.has(b)) - Number(pinnedFolders.has(a)))) {
        rows.push({ path, depth, hasChildren: children.has(path) })
        if (expandedFolders.has(path)) append(path, depth + 1)
      }
    }
    append('', 0)
    return rows
  })

  function parentPath(path: string) {
    return path.slice(0, Math.max(0, path.lastIndexOf('/')))
  }

  async function toggleSearch() {
    searchOpen = !searchOpen
    if (!searchOpen) query = ''
    await tick()
    if (searchOpen) searchInput?.focus()
    else searchButton?.focus()
  }

  function updateDraft(content: string) {
    if (content !== markdown) saveFailed = false
    markdown = content
    dirty = content !== savedMarkdown
  }

  function captureDraft() {
    updateDraft(editor?.readMarkdown() ?? markdown)
  }

  function changeNoteFontSize(increase: boolean) {
    noteFontSize = Math.min(32, Math.max(10, noteFontSize + (increase ? 2 : -2)))
  }

  function toggleTheme() {
    dark = !dark
    try {
      localStorage.setItem('my-simple-ai.theme', dark ? 'dark' : 'light')
    } catch {
      // The current theme still applies when local storage is unavailable.
    }
  }

  function changeSection(next: Section) {
    if (settingsBusy || openingNote) return
    if (section === 'notes' && next !== 'notes') captureDraft()
    context = null
    section = next
  }

  function loadPinnedNotes(root: string) {
    libraryRoot = root
    pinsStorageKey = 'my-simple-ai.pinned-notes:' + root
    pinnedNotes = new Set()
    pinnedFolders = new Set()
    folderOrder = []
    try {
      const paths: unknown = JSON.parse(localStorage.getItem(pinsStorageKey) ?? '[]')
      if (Array.isArray(paths)) pinnedNotes = new Set(paths.filter((path) => typeof path === 'string'))
    } catch {
      // Pins can still be changed for the current session.
    }
    try {
      const paths: unknown = JSON.parse(localStorage.getItem('my-simple-ai.pinned-folders:' + root) ?? '[]')
      if (Array.isArray(paths)) pinnedFolders = new Set(paths.filter((path) => typeof path === 'string'))
    } catch {
      // Pins can still be changed for the current session.
    }
    try {
      const paths: unknown = JSON.parse(localStorage.getItem('my-simple-ai.folder-order:' + root) ?? '[]')
      if (Array.isArray(paths)) folderOrder = paths.filter((path) => typeof path === 'string')
    } catch {
      // An unavailable saved order falls back to alphabetical sorting.
    }
  }

  function setNotePinned(path: string, pinned: boolean) {
    const next = new Set(pinnedNotes)
    if (pinned) next.add(path)
    else next.delete(path)
    savePinnedNotes(next)
  }

  function savePinnedNotes(next: Set<string>) {
    pinnedNotes = next
    try {
      if (pinsStorageKey) localStorage.setItem(pinsStorageKey, JSON.stringify([...next]))
    } catch {
      // Keep the current session's pins if storage is unavailable.
    }
  }

  function savePinnedFolders(next: Set<string>) {
    pinnedFolders = next
    try {
      if (libraryRoot) localStorage.setItem('my-simple-ai.pinned-folders:' + libraryRoot, JSON.stringify([...next]))
    } catch {
      // Keep the current session's pins if storage is unavailable.
    }
  }

  function isEntryPinned(entry: Entry) {
    return (entry.kind === 'folder' ? pinnedFolders : pinnedNotes).has(entry.path)
  }

  function toggleEntryPin(entry: Entry) {
    if (entry.kind === 'note') {
      setNotePinned(entry.path, !isEntryPinned(entry))
      return
    }
    const next = new Set(pinnedFolders)
    if (!next.delete(entry.path)) next.add(entry.path)
    savePinnedFolders(next)
  }

  function startFolderDrag(event: PointerEvent, path: string) {
    if (event.button !== 0 || navigating || updating) return
    suppressFolderClick = false
    folderPointer = { id: event.pointerId, path, x: event.clientX, y: event.clientY, button: event.currentTarget as HTMLElement }
  }

  function clearFolderDrag() {
    draggedFolder = ''
    folderDrop = undefined
    folderPointer = undefined
  }

  function folderDropAt(x: number, y: number): FolderDrop | undefined {
    const element = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-folder-drop]')
    const target = element?.dataset.folderDrop
    if (!element || target === undefined || target === draggedFolder || target.startsWith(draggedFolder + '/')) return
    const row = element.getBoundingClientRect()
    const relativeY = (y - row.top) / row.height
    const position = !target ? 'inside' : relativeY < 0.26 ? 'before' : relativeY > 0.74 ? 'after' : 'inside'
    return { target, position }
  }

  function moveFolderPointer(event: PointerEvent) {
    if (!folderPointer || event.pointerId !== folderPointer.id) return
    if (!draggedFolder) {
      if (Math.hypot(event.clientX - folderPointer.x, event.clientY - folderPointer.y) < 5) return
      draggedFolder = folderPointer.path
      suppressFolderClick = true
      folderPointer.button.setPointerCapture(event.pointerId)
    }
    dragPreview = {
      x: Math.max(0, Math.min(event.clientX + 12, window.innerWidth - 232)),
      y: Math.max(0, Math.min(event.clientY + 12, window.innerHeight - 38)),
    }
    folderDrop = folderDropAt(event.clientX, event.clientY)
  }

  async function finishFolderDrag(event: PointerEvent) {
    if (folderPointer?.id !== event.pointerId) return
    const source = draggedFolder
    const drop = source ? folderDropAt(event.clientX, event.clientY) : undefined
    clearFolderDrag()
    if (!source || !drop || navigating || updating) return
    const parent = drop.position === 'inside' ? drop.target : parentPath(drop.target)
    openingNote = true
    try {
      const previousOrder = orderedFolders
      let destination = source
      if (parent !== parentPath(source)) {
        if (!(await persist())) return
        destination = await moveFolder(source, parent)
      }
      const relocate = (path: string) => relocatePath(path, source, destination)
      const order = previousOrder.filter((path) => path !== source).map(relocate)
      const targetIndex = order.indexOf(drop.target)
      const insertAt = drop.position === 'inside' ? order.length : targetIndex + Number(drop.position === 'after')
      order.splice(insertAt, 0, destination)
      folderOrder = order
      errorMessage = ''
      if (destination !== source) {
        folders = folders.map(relocate)
        notes = notes.map((note) => ({ ...note, path: relocate(note.path) }))
        activePath = relocate(activePath)
        selectedFolder = relocate(selectedFolder)
        expandedFolders = new Set([...expandedFolders].map(relocate))
        if (pinnedNotes.size) savePinnedNotes(new Set([...pinnedNotes].map(relocate)))
        if (pinnedFolders.size) savePinnedFolders(new Set([...pinnedFolders].map(relocate)))
      }
      if (parent) expandedFolders = new Set([...expandedFolders, parent])
      if (libraryRoot) {
        try {
          localStorage.setItem('my-simple-ai.folder-order:' + libraryRoot, JSON.stringify(order))
        } catch {
          errorMessage = 'Папка обновлена, но не удалось сохранить порядок.'
        }
      }
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      openingNote = false
    }
  }

  let closing = false

  async function requestExit() {
    if (closing || settingsBusy || openingNote || createBusy || deletingNote || updating) return
    closing = true
    try {
      if (await persistLatest()) await getCurrentWindow().destroy()
      else changeSection('notes')
    } catch {
      changeSection('notes')
      errorMessage = 'Не удалось закрыть приложение.'
    } finally {
      closing = false
    }
  }
  async function updateNotesFolder(path: string) {
    if (navigating) throw new Error('Дождитесь окончания работы с заметкой.')
    if (!(await persist())) throw new Error('Сохраните открытую заметку перед сменой папки.')
    await setNotesRoot(path)
    loadPinnedNotes(path)
    activePath = ''
    savedMarkdown = ''
    updateDraft('')
    folders = []
    notes = []
    selectedFolder = ''
    expandedFolders = new Set()
    creating = null
    query = ''
    try {
      const library = await listLibrary()
      folders = library.folders
      notes = library.notes
      errorMessage = ''
    } catch {
      errorMessage = 'Папка сохранена, но прочитать заметки пока не удалось.'
    }
  }

  async function openNote(path: string) {
    if (openingNote || saving || path === activePath) return
    openingNote = true
    try {
      errorMessage = ''
      const content = await readNote(path)
      if (!(await persist())) return
      activePath = path
      savedMarkdown = content
      updateDraft(content)
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      openingNote = false
      loading = false
    }
  }

  async function persist() {
    if (deletingNote) return false
    if (pendingSave) return pendingSave
    if (!activePath) return true
    captureDraft()
    if (!dirty) return true
    const write = writeDraft(activePath, markdown)
    pendingSave = write
    try {
      return await write
    } finally {
      pendingSave = undefined
    }
  }

  async function persistLatest() {
    if (pendingSave) await pendingSave
    return persist()
  }

  async function writeDraft(path: string, content: string) {
    try {
      saving = true
      errorMessage = ''
      await saveNote(path, content)
      savedMarkdown = content
      saveFailed = false
      captureDraft()
      return !dirty
    } catch (error) {
      saveFailed = markdown === content
      errorMessage = error instanceof Error ? error.message : String(error)
      return false
    } finally {
      saving = false
    }
  }


  function beginRename(entry: Entry, title: string) {
    if (navigating || updating) return
    context = null
    creating = null
    editing = { ...entry, title }
  }

  async function commitRename(title: string) {
    const entry = editing
    if (!entry || navigating || updating) return
    if (title === entry.title) { editing = null; return }
    createBusy = true
    try {
      if (!(await persistLatest())) return
      if (entry.kind === 'folder') {
        const to = await renameFolder(entry.path, title)
        const relocate = (path: string) => relocatePath(path, entry.path, to)
        folders = folders.map(relocate)
        notes = notes.map(note => ({ ...note, path: relocate(note.path) }))
        selectedFolder = relocate(selectedFolder)
        activePath = relocate(activePath)
        expandedFolders = new Set([...expandedFolders].map(relocate))
        folderOrder = folderOrder.map(relocate)
        if (libraryRoot) {
          try { localStorage.setItem('my-simple-ai.folder-order:' + libraryRoot, JSON.stringify(folderOrder)) } catch {}
        }
        savePinnedNotes(new Set([...pinnedNotes].map(relocate)))
        if (pinnedFolders.size) savePinnedFolders(new Set([...pinnedFolders].map(relocate)))
      } else {
        const [note, content] = await renameNote(entry.path, title)
        notes = notes.map(old => old.path === entry.path ? note : old)
        if (pinnedNotes.has(entry.path)) {
          const next = new Set(pinnedNotes)
          next.delete(entry.path)
          next.add(note.path)
          savePinnedNotes(next)
        }
        if (activePath === entry.path) {
          savedMarkdown = content
          updateDraft(content)
          if (activePath === note.path) editorRevision++
          activePath = note.path
        }
      }
      errorMessage = ''
      editing = null
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally { createBusy = false }
  }

  async function openEntryMenu(event: MouseEvent | KeyboardEvent, entry: Entry, title: string) {
    if (navigating || updating) return
    event.preventDefault()
    const anchor = event.currentTarget as HTMLElement
    const box = anchor.getBoundingClientRect()
    const x = event instanceof MouseEvent && event.clientX ? event.clientX : box.left
    const y = event instanceof MouseEvent && event.clientY ? event.clientY : box.bottom
    context = { ...entry, title, x: Math.max(4, Math.min(x, innerWidth - 156)), y: Math.max(4, Math.min(y, innerHeight - 104)), anchor }
    await tick()
    menuEl?.querySelector('button')?.focus()
  }

  function dismissEntryMenu(restore = false) {
    const anchor = context?.anchor
    context = null
    if (restore) anchor?.focus()
  }

  function entryKey(event: KeyboardEvent, entry: Entry, title: string) {
    if (event.key === 'F2') {
      event.preventDefault()
      beginRename(entry, title)
    } else if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      void openEntryMenu(event, entry, title)
    }
  }

  function menuKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      dismissEntryMenu(true)
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault()
      const buttons = Array.from(menuEl?.querySelectorAll('button') ?? [])
      const current = buttons.findIndex(button => button === document.activeElement)
      const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1
        : (current + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
      buttons[next]?.focus()
    } else if (event.key === 'Tab') {
      dismissEntryMenu(true)
    }
  }

  function askToDeleteEntry(entry: Entry) {
    pendingDelete = entry
    const message = entry.kind === 'folder'
      ? 'Папка «' + entry.path + '» со всем содержимым будет перемещена в .trash внутри папки заметок.'
      : 'Файл «' + entry.path + '» будет удалён с диска без возможности восстановления в приложении.'
    void noteDeleteDialog?.open(message)
  }

  async function deleteSelectedEntry() {
    const target = pendingDelete
    if (!target) return
    const { path, kind } = target
    if (loading || openingNote || createBusy || deletingNote || updating) {
      throw new Error('Дождитесь окончания текущей операции с заметками.')
    }
    const matches = (entry: string) => entry === path || kind === 'folder' && entry.startsWith(path + '/')
    if (kind === 'folder' && matches(activePath) && !(await persistLatest())) {
      throw new Error('Не удалось сохранить открытую заметку. Папка не удалена.')
    }
    deletingNote = true
    try {
      if (pendingSave) await pendingSave
      if (kind === 'folder') {
        await trashFolder(path)
        folders = folders.filter(folder => !matches(folder))
        expandedFolders = new Set([...expandedFolders].filter(folder => !matches(folder)))
        folderOrder = folderOrder.filter(folder => !matches(folder))
        savePinnedFolders(new Set([...pinnedFolders].filter(folder => !matches(folder))))
        if (matches(selectedFolder)) showFolder(parentPath(path))
      } else await deleteNote(path)
      if (matches(activePath)) {
        activePath = ''
        savedMarkdown = ''
        updateDraft('')
      }
      savePinnedNotes(new Set([...pinnedNotes].filter(pin => !matches(pin))))
      notes = notes.filter(note => !matches(note.path))
      errorMessage = ''
    } finally {
      deletingNote = false
    }
  }
  function toggleFolder(path: string) {
    const next = new Set(expandedFolders)
    if (!next.delete(path)) next.add(path)
    expandedFolders = next
  }

  function showFolder(path: string) {
    if (path && !expandedFolders.has(path)) toggleFolder(path)
    if (path === selectedFolder) return
    editing = null
    selectedFolder = path
    query = ''
    creating = null
    activePath = ''
    savedMarkdown = ''
    updateDraft('')
  }

  async function selectFolder(path: string) {
    if (navigating || updating) return
    if (path === selectedFolder) {
      showFolder(path)
      return
    }
    openingNote = true
    try {
      if (await persist()) {
        errorMessage = ''
        showFolder(path)
      }
    } finally {
      openingNote = false
    }
  }

  async function addFolder(title: string) {
    if (!title || navigating || updating) return
    createBusy = true
    try {
      errorMessage = ''
      const parent = selectedFolder
      const path = await createFolder(title, parent)
      folders = [...folders, path]
      if (parent && !expandedFolders.has(parent)) toggleFolder(parent)
      creating = null
      if (await persist()) showFolder(path)
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      createBusy = false
    }
  }

  async function addNote(title: string) {
    if (!title || navigating || updating) return
    createBusy = true
    try {
      if (!(await persist())) return
      const note = await createNote(title, selectedFolder)
      notes = [note, ...notes]
      creating = null
      query = ''
      await openNote(note.path)
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      createBusy = false
    }
  }

  async function showUpdateSettings(button: HTMLButtonElement, tab: 'general' | 'plugins') {
    button.closest('details')?.removeAttribute('open')
    await changeSection('settings')
    if (section === 'settings') settingsTab = tab
  }

  async function lookForUpdate(manual = false) {
    if (checking || downloading || updateReady || updating || !canUpdate) return
    checking = true
    if (manual) updateMessage = ''
    try {
      updateVersion = await checkUpdate()
      if (manual && !updateVersion) updateMessage = 'Установлена последняя версия'
    } catch {
      if (manual) updateMessage = 'Не удалось проверить обновления'
    } finally {
      checking = false
    }
  }

  async function downloadAvailableUpdate() {
    if (downloading || checking || updateReady || !updateVersion) return
    downloading = true
    updateMessage = 'Скачиваю обновление…'
    try {
      await downloadUpdate()
      updateReady = true
      updateMessage = 'Обновление скачано'
    } catch {
      updateMessage = 'Не удалось скачать обновление. Попробуйте ещё раз.'
    } finally {
      downloading = false
    }
  }

  async function applyUpdate() {
    if (updating || openingNote || saving || createBusy || deletingNote || !updateReady) return
    updating = true
    updateMessage = 'Сохраняю заметку и устанавливаю обновление…'
    try {
      if (!(await persist())) {
        updateMessage = 'Сохраните заметку перед обновлением'
        return
      }
      await installUpdate()
      updateReady = false
      updateVersion = null
      updateMessage = 'Обновление установлено'
    } catch {
      updateMessage = 'Не удалось установить обновление. Попробуйте ещё раз.'
    } finally {
      updating = false
    }
  }

  onMount(() => {
    try {
      dark = localStorage.getItem('my-simple-ai.theme') !== 'light'
    } catch {
      // Use the default theme when local storage is unavailable.
    }
    try {
      const font = localStorage.getItem('my-simple-ai.interface-font')
      if (findInterfaceFont(font) && font) interfaceFont = font
    } catch { /* use the default system font */ }
    void refreshCatalog()
    const catalogTimer = setInterval(() => { void refreshCatalog() }, 4 * 60 * 60 * 1000)
    try {
      const saved = readModuleRegistry(localStorage.getItem(moduleRegistryKey))
      modules = releaseBuild ? saved : saved.filter(entry => entry.manifest.id !== modelsPackageId && entry.manifest.id !== legacyModelsPreviewId)
    }
    catch { moduleError = 'Не удалось прочитать список модулей. Блокнот работает без них.' }
    let disposed = false
    let updateTimer: ReturnType<typeof setInterval> | undefined
    const unlistenClose = desktop
      ? getCurrentWindow().onCloseRequested(async (event) => {
        event.preventDefault()
        await requestExit()
      }).catch(() => undefined)
      : undefined
    void (async () => {
      try {
        const [library, root] = await Promise.all([listLibrary(), getNotesRoot().catch(() => '')])
        if (disposed) return
        if (root) loadPinnedNotes(root)
        folders = library.folders
        notes = library.notes
        if (notes[0]) await openNote(notes[0].path)
        else loading = false
      } catch (error) {
        loading = false
        errorMessage = error instanceof Error ? error.message : String(error)
      }
    })()
    void updatesEnabled().then((enabled) => {
      if (disposed || !enabled) return
      canUpdate = true
      void lookForUpdate()
      updateTimer = setInterval(() => { void lookForUpdate() }, 4 * 60 * 60 * 1000)
    }).catch(() => {})
    const shortcut = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.altKey || event.metaKey || event.isComposing) return
      if (event.key.toLowerCase() === 's' || event.code === 'KeyS') {
        event.preventDefault()
        if (section === 'notes' && !updating) void persistLatest()
        return
      }
      if (section !== 'notes' || !activeNote || updating) return
      const increase = ['+', '='].includes(event.key) || ['Equal', 'NumpadAdd'].includes(event.code)
      const decrease = event.key === '-' || ['Minus', 'NumpadSubtract'].includes(event.code)
      if (!increase && !decrease) return
      event.preventDefault()
      changeNoteFontSize(increase)
    }
    window.addEventListener('keydown', shortcut, true)
    return () => {
      disposed = true
      clearInterval(updateTimer)
      clearInterval(catalogTimer)
      void unlistenClose?.then((unlisten) => unlisten?.())
      window.removeEventListener('keydown', shortcut, true)
    }
  })
</script>

<svelte:window onpointermove={moveFolderPointer} onpointerup={finishFolderDrag}
  onpointercancel={clearFolderDrag} onblur={clearFolderDrag} onclick={(event) => { if (context && !menuEl?.contains(event.target as Node)) dismissEntryMenu() }} />

<svelte:head><title>My Simple AI</title></svelte:head>

<div class:light={!dark} class="app-frame" data-interface-font={interfaceFont} style:font-family={(findInterfaceFont(interfaceFont) ?? interfaceFonts[0]).family}>
  <aside class="rail" aria-label="Основное меню" inert={updating}>
    <nav class="nav-stack" aria-label="Разделы приложения">
      <button class:active={section === 'notes'} class="rail-button" title="Заметки" aria-label="Заметки"
        aria-current={section === 'notes' ? 'page' : undefined}
        onclick={() => changeSection('notes')}><Icon name="note" size={17} /></button>
      {#each enabledModules as { manifest } (manifest.id)}
        {@const route = `plugin:${manifest.id}` as const}
        <button class="rail-button plugin-shortcut" class:active={section === route}
          title={manifest.label} aria-label={manifest.label} aria-current={section === route ? 'page' : undefined}
          onclick={() => changeSection(route)}><span aria-hidden="true">{Array.from(manifest.label.trim())[0]}</span></button>
      {/each}
      <button class:active={section === 'settings'} class="rail-button" title="Настройки" aria-label="Настройки"
        aria-current={section === 'settings' ? 'page' : undefined}
        onclick={() => changeSection('settings')}><Icon name="settings" size={18} /></button>
    </nav>
  </aside>

  <main class="workspace">
    <header class="topbar">
      <div class="title-block">
        <h1>{section === 'notes' ? 'Заметки' : section === 'settings' ? 'Настройки' : selectedModule?.manifest.label}</h1>
        {#if section === 'settings' && canUpdate && settingsTab === 'general'}<p aria-live="polite">{updateMessage}</p>{/if}
      </div>
      <div class="top-actions">
        {#if updateVersion || availablePluginUpdates.length}
          <details class="updates-control">
            <summary class="button primary">Доступны обновления</summary>
            <div class="updates-menu" aria-label="Доступные обновления">
              {#if updateVersion}
                <button class="button" disabled={settingsBusy || updating}
                  onclick={(event) => showUpdateSettings(event.currentTarget, 'general')}>Приложение · {updateVersion}</button>
              {/if}
              {#if availablePluginUpdates.length}
                <button class="button" disabled={settingsBusy || updating}
                  onclick={(event) => showUpdateSettings(event.currentTarget, 'plugins')}>Плагины · {availablePluginUpdates.length}</button>
              {/if}
            </div>
          </details>
        {/if}
        {#if section === 'settings' && canUpdate && settingsTab === 'general'}
          {#if updateReady}
            <button class="button primary" disabled={updating || settingsBusy || openingNote || saving || createBusy || deletingNote} onclick={applyUpdate}>
              {updating ? 'Устанавливаю…' : 'Перезапустить для обновления'}
            </button>
          {:else if updateVersion}
            <button class="button primary" disabled={downloading || checking} onclick={downloadAvailableUpdate}>
              {downloading ? 'Скачиваю…' : `Обновить до ${updateVersion}`}
            </button>
          {:else}
            <button class="button update-check" disabled={checking || updating} onclick={() => lookForUpdate(true)}>
              {checking ? 'Проверяю…' : 'Проверить обновления'}
            </button>
          {/if}
        {/if}
        {#if section === 'notes' && activeNote}
          <div class:dirty class="save-state"><i></i>{saving ? 'Сохранение…' : dirty ? 'Не сохранено' : 'Сохранено'}</div>
        {/if}
      </div>
    </header>

    {#if section !== 'notes'}
      <div class="settings-panel">
        {#if section === 'settings'}
          <nav class="settings-nav" aria-label="Разделы настроек">
            {#each settingsTabs as tab (tab.id)}
              <button class="button" class:primary={settingsTab === tab.id} aria-pressed={settingsTab === tab.id}
                disabled={settingsBusy || updating} onclick={() => settingsTab = tab.id}>{tab.label}</button>
            {/each}
          </nav>
        {/if}
        {#if moduleError && (settingsTab === 'plugins' || selectedModule)}<p class="error-banner" role="alert">{moduleError}</p>{/if}
        {#if releaseBuild && selectedPackage && selectedModule}
          {#key selectedPackage}
            {#if selectedPackage === 'chat' && memoryEnabled}
              <PluginFrame id="memory" title="Контекст памяти" {dark} {modelEnabled} {memoryEnabled} hidden bind:this={memoryFrame} />
            {/if}
            <PluginFrame id={selectedPackage} title={selectedModule.manifest.label} {dark} {modelEnabled} {memoryEnabled}
              memory={(action, prompt) => {
                if (!memoryFrame) return Promise.reject(Error('Память ещё загружается. Повторите отправку.'))
                return memoryFrame.memoryService(action, prompt)
              }} />
          {/key}
        {:else if __MSA_MODELS_CANDIDATE__ && !import.meta.env.DEV && selectedModule?.manifest.id === modelsPackageId}
          {#await import('./lib/ModelsNative.svelte') then loaded}
            <loaded.default />
          {:catch}
            <p class="error-banner" role="alert">Не удалось открыть настройки «Моделей».</p>
          {/await}
        {:else if import.meta.env.DEV && selectedModule?.manifest.id === modelsPackageId}
          {#await import('./lib/ModelsPreview.svelte') then loaded}
            <loaded.default />
          {:catch}
            <p class="error-banner" role="alert">Не удалось открыть настройки моделей.</p>
          {/await}
        {:else if import.meta.env.DEV && selectedModule?.manifest.id === chatPreviewId}
          {#await import('./lib/ChatWorkspacePreview.svelte') then loaded}
            <loaded.default modelEnabled={modelsPackage?.installed === true}
              memoryEnabled={modules.some(item => item.installed && item.manifest.id === memoryPreviewId)} />
          {:catch}
            <p class="error-banner" role="alert">Не удалось открыть чат.</p>
          {/await}
        {:else if import.meta.env.DEV && selectedModule?.manifest.id === memoryPreviewId}
          {#await import('./lib/MemoryPreview.svelte') then loaded}
            <loaded.default />
          {:catch}
            <p class="error-banner" role="alert">Не удалось открыть настройки памяти.</p>
          {/await}
        {:else if import.meta.env.DEV && selectedModule?.manifest.id === autotestsPreviewId}
          {#await import('./lib/AutotestsWorkspacePreview.svelte') then loaded}
            <loaded.default />
          {:catch}
            <p class="error-banner" role="alert">Не удалось открыть автотесты.</p>
          {/await}
        {:else if selectedModule}
          <div class="settings-content">
            <section class="settings-card">
              <strong>{selectedModule.manifest.label}</strong>
              <p>{selectedModule.manifest.description}</p>
              <label>
                <input type="checkbox" checked={selectedModule.value} disabled={updating || settingsBusy}
                  onchange={event => {
                    if (selectedModule) {
                      changeModuleValue(selectedModule.manifest.id, event.currentTarget.checked)
                      event.currentTarget.checked = selectedModule.value
                    }
                  }} />
                {selectedModule.manifest.setting.label}
              </label>
            </section>
          </div>
        {:else if settingsTab === 'notes'}
          <NotesSettings onChange={updateNotesFolder} disabled={updating} bind:busy={settingsBusy} />
        {:else if settingsTab === 'plugins'}
          <NotebookModuleManager modules={allModules} {catalog} {catalogStatus} checking={catalogChecking} disabled={updating || settingsBusy || nativeMutating}
            onPackageFile={releaseBuild ? async source => rememberPackage(await release.installFile(source)) : undefined}
            onReconnect={reconnectModule} onInstall={installModule} onDisconnect={disconnectModule} onDelete={deleteModule}
            onApply={applyAvailablePlugin} onRefresh={refreshCatalog} />
        {:else}
          <GeneralSettings {dark} font={interfaceFont} disabled={updating} onToggleTheme={toggleTheme} onFont={changeInterfaceFont} />
        {/if}
      </div>

    {:else if section === 'notes'}
      <div class="notes-layout" style:--note-folder-width={`${noteFolderWidth}px`} style:--note-list-width={`${noteListWidth}px`} inert={updating}>
        <section class="folder-panel" aria-label="Папки">
          <div class="panel-heading">
            <strong>Папки</strong>
            <button class="accent-button" title="Новая папка" aria-label="Новая папка" disabled={navigating} aria-expanded={creating === 'folder'} onclick={() => creating = creating === 'folder' ? null : 'folder'}><Icon name="folder-plus" size={18} /></button>
          </div>
          <div class="folder-list">
            <button class="folder-root" class:active={!selectedFolder} class:drop-inside={folderDrop?.target === ''}
              title="Все заметки. Перетащите сюда папку, чтобы переместить её в корень."
              aria-current={!selectedFolder ? 'true' : undefined} disabled={navigating} onclick={() => selectFolder('')}
              data-folder-drop="">
              <Icon name="note" size={17} /><span>Все заметки</span>
            </button>
            {#if creating === 'folder'}
              <NotebookNameInput label="Имя папки" disabled={navigating} onCommit={addFolder} onCancel={() => creating = null} />            {/if}
            {#each visibleFolders as { path, depth, hasChildren } (path)}
              {@const title = path.split('/').at(-1)}
              <div class="folder-row" class:active={selectedFolder === path} class:dragging-folder={path === draggedFolder}
                class:drop-before={folderDrop?.target === path && folderDrop.position === 'before'}
                class:drop-inside={folderDrop?.target === path && folderDrop.position === 'inside'}
                class:drop-after={folderDrop?.target === path && folderDrop.position === 'after'}
                style:--depth={depth} data-folder-drop={path}>
                {#if hasChildren}
                  {@const toggleLabel = expandedFolders.has(path) ? `Свернуть ${title}` : `Развернуть ${title}`}
                  <button class="folder-toggle" aria-expanded={expandedFolders.has(path)} title={toggleLabel} aria-label={toggleLabel} onclick={() => toggleFolder(path)}>
                    <Icon name="chevron" size={13} />
                  </button>
                {:else}
                  <span class="folder-toggle-spacer"></span>
                {/if}
                {#if editing?.kind === 'folder' && editing.path === path}
                  <NotebookNameInput label="Новое имя папки" initial={editing.title} disabled={navigating} onCommit={commitRename} onCancel={() => editing = null} />
                {:else}
                  <button class="folder-select" title={path} aria-current={selectedFolder === path ? 'true' : undefined}
                    disabled={navigating} onpointerdown={(event) => startFolderDrag(event, path)}
                    oncontextmenu={(event) => openEntryMenu(event, { kind: 'folder', path }, title ?? path)}
                    onkeydown={(event) => entryKey(event, { kind: 'folder', path }, title ?? path)}
                    ondblclick={() => beginRename({ kind: 'folder', path }, title ?? path)}
                    onclick={(event) => { if (!suppressFolderClick || event.detail === 0) void selectFolder(path) }}>
                    <Icon name="folder" size={15} /><span class="entry-label">{title}</span>
                    {#if pinnedFolders.has(path)}<span class="pin-indicator" title="Закреплено" aria-hidden="true"><Icon name="pin" size={13} /></span>{/if}
                  </button>
                {/if}              </div>
            {/each}
          </div>
          <PanelDivider bind:width={noteFolderWidth} storageKey="my-simple-ai-note-folder-width" label="Ширина панели папок" minWidth={134} maxWidth={300} />
        </section>
        <section class="library-panel" aria-label="Заметки">
          <div class="panel-heading">
            <div><strong>Заметки</strong><span>{folderNotes.length}</span></div>
            <div>
              <button class="accent-button" title={searchOpen ? 'Закрыть поиск заметок' : 'Поиск заметок'}
                aria-label={searchOpen ? 'Закрыть поиск заметок' : 'Поиск заметок'} aria-expanded={searchOpen}
                bind:this={searchButton} onclick={toggleSearch}><Icon name="search" size={15} /></button>
              <button class="accent-button" title="Новая заметка" aria-label="Новая заметка" disabled={navigating} aria-expanded={creating === 'note'} onclick={() => creating = creating === 'note' ? null : 'note'}><Icon name="plus" size={16} /></button>
            </div>
          </div>
          {#if searchOpen}
            <div class="search">
              <input class="notebook-input" bind:this={searchInput} bind:value={query} aria-label="Поиск заметок" title="Поиск заметок" placeholder="Поиск заметок" onkeydown={(event) => { if (event.key === 'Escape') void toggleSearch() }} />
            </div>
          {/if}
          <div class="note-list">
            {#if creating === 'note'}
              <NotebookNameInput label="Имя заметки" disabled={navigating} onCommit={addNote} onCancel={() => creating = null} />            {/if}
            {#each filteredNotes as note (note.path)}
              {@const pinned = pinnedNotes.has(note.path)}
              <div class="note-row" class:active={note.path === activePath}>
                {#if editing?.kind === 'note' && editing.path === note.path}
                  <NotebookNameInput label="Новое имя заметки" initial={editing.title} disabled={navigating} onCommit={commitRename} onCancel={() => editing = null} />
                {:else}
                  <button type="button" class="note-card" title={note.title} aria-current={note.path === activePath ? 'true' : undefined}
                    disabled={navigating} onclick={() => openNote(note.path)}
                    oncontextmenu={(event) => openEntryMenu(event, { kind: 'note', path: note.path }, note.title)}
                    onkeydown={(event) => entryKey(event, { kind: 'note', path: note.path }, note.title)}
                    ondblclick={() => beginRename({ kind: 'note', path: note.path }, note.title)}>
                    <span class="entry-label">{note.title}</span>
                    {#if pinned}<span class="pin-indicator" title="Закреплено" aria-hidden="true"><Icon name="pin" size={13} /></span>{/if}
                  </button>
                {/if}
              </div>
            {:else}
              {#if !loading && creating !== 'note'}
                <p class="list-empty">{searchTerm ? 'Ничего не найдено' : selectedFolder ? 'В папке пока нет заметок' : 'Пока нет заметок'}</p>
              {/if}
            {/each}
          </div>
          <PanelDivider bind:width={noteListWidth} storageKey="my-simple-ai-note-list-width" label="Ширина списка заметок" minWidth={176} maxWidth={330} />
        </section>
        <DeleteDialog bind:this={noteDeleteDialog} heading={pendingDelete?.kind === 'folder' ? 'Удалить папку?' : 'Удалить заметку?'} onDelete={deleteSelectedEntry} />
        <section class="document-panel" aria-label="Документ">
          {#if errorMessage}<div class="error-banner" role="alert">{errorMessage}</div>{/if}
          {#if loading}
            <div class="loading"><i></i><span>Открываю заметку</span></div>
          {:else if activeNote}
            <div class="document-title"><h2>{activeNote.title}</h2><p title={activeNote.path}>{activeNote.path}</p></div>
            {#key activePath + "#" + editorRevision}
              <MarkdownEditor bind:this={editor} value={markdown} fontSize={noteFontSize} onChange={updateDraft} onZoom={changeNoteFontSize} />
            {/key}
          {:else}
            <div class="empty"><Icon name="note" size={23} /><h2>Выберите или создайте заметку</h2></div>
          {/if}
        </section>
      </div>
    {/if}
  </main>
    {#if context}
      <div class="entry-context" role="menu" aria-label="Действия с записью" tabindex="-1" bind:this={menuEl}
        style:left={context.x + 'px'} style:top={context.y + 'px'} onkeydown={menuKey}>
        <button type="button" class="button quiet" role="menuitem" onclick={() => {
          if (context) beginRename(context, context.title)
        }}>Редактировать</button>
        <button type="button" class="button quiet" role="menuitem" onclick={() => {
          if (context) { const entry = context; dismissEntryMenu(true); toggleEntryPin(entry) }
        }}>{isEntryPinned(context) ? 'Открепить' : 'Закрепить'}</button>
        <button type="button" class="button quiet danger" role="menuitem" onclick={() => {
          if (context) { const entry = context; dismissEntryMenu(true); askToDeleteEntry(entry) }
        }}>Удалить</button>
      </div>
    {/if}
  {#if draggedFolder}
    <div class="folder-drag-preview" aria-hidden="true" style:left={dragPreview.x + 'px'} style:top={dragPreview.y + 'px'}>
      <Icon name="folder" size={17} />
      <span>{draggedFolder.split('/').at(-1)}</span>
    </div>
  {/if}
</div>

<style>
  .rail { min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  .plugin-shortcut { font-size: 15px; font-weight: 600; }
</style>
