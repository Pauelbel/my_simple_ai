<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { onMount, tick } from 'svelte'
  import NotesSettings from './lib/NotesSettings.svelte'
  import CaptureFolderSetting from './lib/CaptureFolderSetting.svelte'
  import ScreenshotTools from './lib/ScreenshotTools.svelte'
  import ModelSettings from './lib/ModelSettings.svelte'
  import BrowserSettings from './lib/BrowserSettings.svelte'
  import SystemPromptSettings from './lib/SystemPromptSettings.svelte'
  import { defaultSystemPrompt, loadSystemPrompt, saveSystemPrompt } from './lib/chat-prompt'
  import Skills from './lib/Skills.svelte'
  import { commands, defaultBrowserSettings, loadBrowserSettings, saveBrowserSettings, type BrowserSettings as BrowserPreferences } from './lib/browser-settings'
  import { parseModelConfig, readModelConfig, selectModel, writeModelConfig, type ModelConfig } from './lib/model-config'
  import Collections from './lib/Collections.svelte'
  import Icon from './lib/Icon.svelte'
  import FieldFrame from './lib/FieldFrame.svelte'
  import DeleteDialog from './lib/DeleteDialog.svelte'
  import BrowserPanel from './lib/BrowserPanel.svelte'
  import Chat from './lib/Chat.svelte'
  import PanelDivider from './lib/PanelDivider.svelte'
  import MarkdownEditor from './lib/MarkdownEditor.svelte'
  import { remapCollectionNotes } from './lib/collections-storage'
  import {
    checkUpdate, createFolder, createNote, deleteNote, downloadUpdate, getNotesRoot, installUpdate, listLibrary, readNote, saveNote, setNotesRoot,
    moveFolder, relocatePath, updatesEnabled, type NoteSummary,
  } from './lib/bridge'

  type Section = 'notes' | 'skills' | 'collections' | 'chat' | 'tools' | 'settings'
  const sectionTitles: Record<Section, string> = {
    notes: 'Заметки', skills: 'Навыки', collections: 'Коллекции', chat: 'Чат', tools: 'Тулы', settings: 'Настройки',
  }
  type FolderDrop = { target: string; position: 'before' | 'inside' | 'after' }

  let section: Section = $state('notes')
  let settingsBusy = $state(false)
  let settingsTab = $state<'general' | 'models' | 'browser' | 'screenshots'>('general')
  let browserSettings = $state<BrowserPreferences>({ ...defaultBrowserSettings, disabled: commands.map(command => command.kind) })
  let browserSettingsReady = $state(false)
  let browserSettingsError = $state('')
  let systemPrompt = $state<string>()
  let systemPromptError = $state('')

  async function applySystemPrompt(prompt: string) {
    settingsBusy = true
    try {
      await saveSystemPrompt(prompt)
      systemPrompt = prompt
      systemPromptError = ''
    } finally { settingsBusy = false }
  }

  async function saveBrowserPreferences(settings: BrowserPreferences) {
    settingsBusy = true
    try {
      await saveBrowserSettings(settings)
      browserSettings = settings
    } finally { settingsBusy = false }
  }
  let modelConfig = $state(readModelConfig())
  let modelConfigReady = $state(false)
  let modelDiskWritable = false
  let modelStorageError = $state('')
  let modelSelection = $derived(modelConfigReady ? selectModel(modelConfig) : null)

  async function saveModelConfig(next: ModelConfig) {
    if (!modelDiskWritable) throw new Error('Хранилище подключений недоступно. Проверьте доступ к файлу настроек.')
    await invoke('save_app_data', { kind: 'modelProfiles', data: $state.snapshot(next) })
    modelConfig = next
    writeModelConfig(next)
    modelStorageError = ''
  }

  async function saveChatModel(next: ModelConfig) {
    settingsBusy = true
    try { await saveModelConfig(next) } finally { settingsBusy = false }
  }

  onMount(() => {
    if (!desktop) { modelConfigReady = true; return }
    void loadSystemPrompt().then(prompt => { systemPrompt = prompt }).catch(error => {
      systemPromptError = 'Не удалось прочитать системный промпт. Используется значение по умолчанию. ' + String(error)
      systemPrompt = defaultSystemPrompt
    })
    if (browserAvailable) void loadBrowserSettings().then(settings => {
      browserSettings = settings
      browserSettingsReady = true
    }).catch(error => { browserSettingsError = String(error) })
    void invoke<unknown>('load_app_data', { kind: 'modelProfiles' }).then(async data => {
      const saved = parseModelConfig(data)
      if (saved) modelConfig = saved
      else if (data !== null) throw new Error('Invalid model profiles')
      modelDiskWritable = true
      if (!saved && modelConfig.profiles.length) await saveModelConfig(modelConfig)
    }).catch(() => {
      modelStorageError = 'Не удалось загрузить модели из файла приложения.'
    }).finally(() => { modelConfigReady = true })
  })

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
  let pinsStorageKey = ''
  let activePath = $state('')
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
  let noteTitle = $state('')
  let folderTitle = $state('')
  let createBusy = $state(false)
  let deletingNote = $state(false)
  let noteDeleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let noteToDelete: string | undefined
  let canUpdate = $state(false)
  let updateVersion = $state<string | null>(null)
  let checking = $state(false)
  let downloading = $state(false)
  let updateReady = $state(false)
  let updating = $state(false)
  let updateMessage = $state('')

  const desktop = '__TAURI_INTERNALS__' in window
  const browserAvailable = desktop && /Windows/i.test(navigator.userAgent)
  let browserOpen = $state(false)
  let browserPageUrl = $state('')
  let browserTabId = $state('')
  let browserPanel = $state<ReturnType<typeof BrowserPanel>>()
  let workspaceCollapsed = $state(false)
  let browserOnly = $derived(browserOpen && workspaceCollapsed)

  function closeBrowser() {
    browserOpen = false
    workspaceCollapsed = false
  }

  function toggleBrowser() {
    if (browserOpen) closeBrowser()
    else {
      browserPanel?.ensureTab()
      browserOpen = true
    }
  }

  function openChatLink(url: string): boolean {
    if (updating || !browserPanel?.addTab(url)) return false
    browserOpen = true
    workspaceCollapsed = false
    return true
  }

  function toggleSection(next: Section) {
    if (settingsBusy || openingNote || updating) return
    if (browserOpen && section === next && !workspaceCollapsed) {
      workspaceCollapsed = true
      return
    }
    changeSection(next)
  }
  let viewportWidth = $state(window.innerWidth)
  let preferredBrowserWidth = $state(Math.round(window.innerWidth * .4))
  const browserMinWidth = 320
  let browserMaxWidth = $derived(Math.max(browserMinWidth, Math.min(1100, viewportWidth - 368)))
  let browserWidth = $derived(Math.min(browserMaxWidth, Math.max(browserMinWidth, preferredBrowserWidth)))
  async function readBrowserResizeMouse() {
    const point = await invoke<{ x: number; down: boolean }>('browser_resize_mouse')
    return { x: point.x / window.devicePixelRatio, down: point.down }
  }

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
      for (const path of children.get(parent) ?? []) {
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
    section = next
    workspaceCollapsed = false
  }

  function loadPinnedNotes(root: string) {
    libraryRoot = root
    pinsStorageKey = 'my-simple-ai.pinned-notes:' + root
    pinnedNotes = new Set()
    folderOrder = []
    try {
      const paths: unknown = JSON.parse(localStorage.getItem(pinsStorageKey) ?? '[]')
      if (Array.isArray(paths)) pinnedNotes = new Set(paths.filter((path) => typeof path === 'string'))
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
      }
      if (parent) expandedFolders = new Set([...expandedFolders, parent])
      if (libraryRoot) {
        try {
          localStorage.setItem('my-simple-ai.folder-order:' + libraryRoot, JSON.stringify(order))
          if (destination !== source) remapCollectionNotes(libraryRoot, source, destination)
        } catch {
          errorMessage = 'Папка обновлена, но не удалось сохранить порядок или обновить ссылки в коллекциях.'
        }
      }
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      openingNote = false
    }
  }

  let closing = false

  async function closeApplication(hideToTray: boolean) {
    if (closing || settingsBusy || openingNote || createBusy || deletingNote || updating) return
    closing = true
    const appWindow = getCurrentWindow()
    try {
      if (!(await persistLatest())) {
        changeSection('notes')
        if (browserAvailable && !hideToTray) {
          await appWindow.show()
          await appWindow.unminimize()
          await appWindow.setFocus()
        }
        return
      }
      if (hideToTray) await appWindow.hide()
      else {
        if (browserAvailable) await invoke('stop_video_recording')
        await appWindow.destroy()
      }
    } catch {
      changeSection('notes')
      errorMessage = hideToTray ? 'Не удалось свернуть приложение в трей.' : 'Не удалось закрыть приложение.'
    } finally {
      closing = false
    }
  }

  function requestExit() {
    return closeApplication(false)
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

  function askToDeleteNote(note: NoteSummary) {
    noteToDelete = note.path
    void noteDeleteDialog?.open(`Файл «${note.path}» будет удалён с диска без возможности восстановления в приложении.`)
  }

  async function deleteSelectedNote() {
    const path = noteToDelete
    if (!path) return
    if (loading || openingNote || createBusy || deletingNote || updating) {
      throw new Error('Дождитесь окончания текущей операции с заметками.')
    }
    deletingNote = true
    try {
      if (pendingSave) await pendingSave
      await deleteNote(path)
      if (pinnedNotes.has(path)) setNotePinned(path, false)
      if (activePath === path) {
        activePath = ''
        savedMarkdown = ''
        updateDraft('')
        errorMessage = ''
      }
      notes = notes.filter(note => note.path !== path)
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

  async function addFolder(event: SubmitEvent) {
    event.preventDefault()
    const title = folderTitle.trim()
    if (!title || navigating || updating) return
    createBusy = true
    try {
      errorMessage = ''
      const parent = selectedFolder
      const path = await createFolder(title, parent)
      folders = [...folders, path]
      if (parent && !expandedFolders.has(parent)) toggleFolder(parent)
      creating = null
      folderTitle = ''
      if (await persist()) showFolder(path)
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      createBusy = false
    }
  }

  async function addNote(event: SubmitEvent) {
    event.preventDefault()
    const title = noteTitle.trim()
    if (!title || navigating || updating) return
    createBusy = true
    try {
      if (!(await persist())) return
      const note = await createNote(title, selectedFolder)
      notes = [note, ...notes]
      creating = null
      noteTitle = ''
      query = ''
      await openNote(note.path)
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      createBusy = false
    }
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
    let disposed = false
    let updateTimer: ReturnType<typeof setInterval> | undefined
    const unlistenClose = desktop
      ? getCurrentWindow().onCloseRequested(async (event) => {
        event.preventDefault()
        await closeApplication(browserAvailable)
      }).catch(() => undefined)
      : undefined
    const unlistenTrayExit = browserAvailable
      ? getCurrentWindow().listen('tray-exit-requested', requestExit).catch(() => undefined)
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
      void unlistenClose?.then((unlisten) => unlisten?.())
      void unlistenTrayExit?.then((unlisten) => unlisten?.())
      window.removeEventListener('keydown', shortcut, true)
    }
  })
</script>

<svelte:window bind:innerWidth={viewportWidth} onpointermove={moveFolderPointer} onpointerup={finishFolderDrag}
  onpointercancel={clearFolderDrag} onblur={clearFolderDrag} />

<svelte:head><title>My Simple AI</title></svelte:head>

<div class:light={!dark} class:with-browser={browserOpen} class:browser-only={browserOnly} class="app-frame" style:--browser-width={`${browserWidth}px`}>
  <aside class="rail" aria-label="Основное меню" inert={updating}>
    <nav class="nav-stack">
      <button class:active={!browserOnly && section === 'notes'} class="rail-button" title="Заметки"
        aria-current={!browserOnly && section === 'notes' ? 'true' : undefined}
        onclick={() => toggleSection('notes')}><Icon name="note" size={17} /></button>
      {#if desktop}
        <button class:active={!browserOnly && section === 'skills'} class="rail-button" title="Навыки"
          aria-current={!browserOnly && section === 'skills' ? 'true' : undefined}
          onclick={() => toggleSection('skills')}><Icon name="skills" size={17} /></button>
      {/if}
      <button class:active={!browserOnly && section === 'collections'} class="rail-button" title="Коллекции"
        aria-current={!browserOnly && section === 'collections' ? 'true' : undefined}
        onclick={() => toggleSection('collections')}><Icon name="table" size={17} /></button>
      {#if desktop}
        <button class:active={!browserOnly && section === 'chat'} class="rail-button" title="Чат" aria-label="Чат"
          aria-current={!browserOnly && section === 'chat' ? 'true' : undefined}
          onclick={() => toggleSection('chat')}><Icon name="chat" size={17} /></button>
      {/if}
      {#if browserAvailable}
        <button class:active={!browserOnly && section === 'tools'} class="rail-button" title="Тулы"
          aria-label="Тулы" aria-current={!browserOnly && section === 'tools' ? 'true' : undefined}
          onclick={() => toggleSection('tools')}><Icon name="screenshot" size={17} /></button>
        <button class:active={browserOpen} class="rail-button" title="Браузер" aria-label="Браузер"
          aria-expanded={browserOpen} onclick={toggleBrowser}><Icon name="globe" size={17} /></button>
      {/if}
      <button class="rail-button" title="Сменить тему" onclick={toggleTheme}><Icon name={dark ? 'sun' : 'moon'} size={17} /></button>
      <button class:active={!browserOnly && section === 'settings'} class="rail-button" title="Настройки"
        aria-current={!browserOnly && section === 'settings' ? 'true' : undefined}
        onclick={() => toggleSection('settings')}><Icon name="settings" size={17} /></button>
      <button class="rail-button danger" title="Выйти" disabled={!desktop || settingsBusy || openingNote || createBusy || deletingNote}
        onclick={requestExit}><Icon name="exit" size={17} /></button>
    </nav>
  </aside>

  <main class="workspace" hidden={browserOnly}>
    <header class="topbar">
      <div class="title-block">
        <h1>{sectionTitles[section]}</h1>
        {#if section === 'settings' && canUpdate}<p aria-live="polite">{updateMessage}</p>{/if}
      </div>
      <div class="top-actions">
        {#if section === 'settings' && canUpdate}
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

    {#if section === 'settings'}
      <div class="settings-panel">
        {#if desktop}
          <nav class="settings-nav" aria-label="Разделы настроек">
            <button class="button" class:primary={settingsTab === 'general'} aria-pressed={settingsTab === 'general'}
              disabled={settingsBusy || updating} onclick={() => settingsTab = 'general'}>Общие</button>
            <button class="button" class:primary={settingsTab === 'models'} aria-pressed={settingsTab === 'models'}
              disabled={settingsBusy || updating} onclick={() => settingsTab = 'models'}>Модели</button>
            <button class="button" class:primary={settingsTab === 'browser'} aria-pressed={settingsTab === 'browser'}
              disabled={settingsBusy || updating} onclick={() => settingsTab = 'browser'}>Чат и браузер</button>
            {#if browserAvailable}
              <button class="button" class:primary={settingsTab === 'screenshots'} aria-pressed={settingsTab === 'screenshots'}
                disabled={settingsBusy || updating} onclick={() => settingsTab = 'screenshots'}>Скриншоты и видео</button>
            {/if}
          </nav>
        {/if}
        {#if desktop && settingsTab === 'models'}
          {#if modelStorageError}<p class="error-banner" role="status">{modelStorageError}</p>{/if}
          {#if modelConfigReady}
            <ModelSettings config={modelConfig} onSave={saveModelConfig} bind:busy={settingsBusy} disabled={updating} />
          {/if}
        {:else if desktop && settingsTab === 'browser'}
          <div class="settings-content chat-settings">
            {#if systemPromptError}<p class="status error" role="status">{systemPromptError}</p>{/if}
            {#if systemPrompt !== undefined}
              <SystemPromptSettings prompt={systemPrompt} onSave={applySystemPrompt} disabled={updating || settingsBusy} />
            {/if}
            {#if browserAvailable}
              {#if browserSettingsError}<p class="status error" role="status">{browserSettingsError}</p>{/if}
              <BrowserSettings settings={browserSettings} onSave={saveBrowserPreferences} disabled={updating || settingsBusy || !browserSettingsReady} />
            {/if}
          </div>
        {:else if browserAvailable && settingsTab === 'screenshots'}
          <div class="settings-content capture-folders">
            <CaptureFolderSetting kind="screenshots" disabled={updating} />
            <CaptureFolderSetting kind="videos" disabled={updating} />
          </div>
        {:else}
          <NotesSettings onChange={updateNotesFolder} {dark} onToggleTheme={toggleTheme} disabled={updating} bind:busy={settingsBusy} />
        {/if}
      </div>
    {:else if section === 'collections'}
      <Collections {notes} onOpenNote={(path) => { changeSection('notes'); void openNote(path) }} />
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
              <form class="new-note-form" onsubmit={addFolder}>
                <FieldFrame>
                  <input aria-label="Имя папки" title="Введите имя папки" placeholder="Имя папки" maxlength="80" bind:value={folderTitle} required />
                </FieldFrame>
                <button type="submit" class="button primary folder-submit" title="Создать папку" aria-label="Создать папку"
                  disabled={navigating || !folderTitle.trim()}><Icon name="check" size={16} /></button>
              </form>
            {/if}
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
                <button class="folder-select" title={path} aria-current={selectedFolder === path ? 'true' : undefined}
                  disabled={navigating} onpointerdown={(event) => startFolderDrag(event, path)}
                  onclick={(event) => { if (!suppressFolderClick || event.detail === 0) void selectFolder(path) }}>
                  <Icon name="folder" size={15} /><span>{title}</span>
                </button>
              </div>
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
              <FieldFrame>
                <input bind:this={searchInput} bind:value={query} aria-label="Поиск заметок" title="Поиск заметок" placeholder="Поиск заметок" onkeydown={(event) => { if (event.key === 'Escape') void toggleSearch() }} />
              </FieldFrame>
            </div>
          {/if}
          <div class="note-list">
            {#if creating === 'note'}
              <form class="new-note-form" onsubmit={addNote}>
                <FieldFrame>
                  <input aria-label="Имя заметки" title="Введите имя заметки" placeholder="Имя заметки" maxlength="80" bind:value={noteTitle} required />
                </FieldFrame>
                <button class="button primary" disabled={navigating || !noteTitle.trim()}>Создать</button>
              </form>
            {/if}
            {#each filteredNotes as note (note.path)}
              {@const pinned = pinnedNotes.has(note.path)}
              <div class="note-row list-item-with-action note-row-with-pin" class:active={note.path === activePath}>
                <button type="button" class="note-card" title={note.title} aria-current={note.path === activePath ? 'true' : undefined} disabled={navigating} onclick={() => openNote(note.path)}>
                  {note.title}
                </button>
                <button type="button" class="list-delete" title="Удалить заметку" aria-label={`Удалить заметку «${note.title}»`}
                  disabled={navigating} onclick={() => askToDeleteNote(note)}><Icon name="trash" size={14} /></button>
                <button type="button" class="list-pin" class:pinned title={pinned ? 'Открепить заметку' : 'Закрепить заметку'}
                  aria-label={`${pinned ? 'Открепить' : 'Закрепить'} заметку «${note.title}»`} aria-pressed={pinned}
                  onclick={() => setNotePinned(note.path, !pinned)}><Icon name="star" size={14} /></button>
              </div>
            {:else}
              {#if !loading && creating !== 'note'}
                <p class="list-empty">{searchTerm ? 'Ничего не найдено' : selectedFolder ? 'В папке пока нет заметок' : 'Пока нет заметок'}</p>
              {/if}
            {/each}
          </div>
          <PanelDivider bind:width={noteListWidth} storageKey="my-simple-ai-note-list-width" label="Ширина списка заметок" minWidth={176} maxWidth={330} />
        </section>
        <DeleteDialog bind:this={noteDeleteDialog} heading="Удалить заметку?" onDelete={deleteSelectedNote} />
        <section class="document-panel" aria-label="Документ">
          {#if errorMessage}<div class="error-banner" role="alert">{errorMessage}</div>{/if}
          {#if loading}
            <div class="loading"><i></i><span>Открываю заметку</span></div>
          {:else if activeNote}
            <div class="document-title"><h2>{activeNote.title}</h2><p title={activeNote.path}>{activeNote.path}</p></div>
            {#key activePath}
              <MarkdownEditor bind:this={editor} value={markdown} fontSize={noteFontSize} onChange={updateDraft} onZoom={changeNoteFontSize} />
            {/key}
          {:else}
            <div class="empty"><Icon name="note" size={23} /><h2>Выберите или создайте заметку</h2></div>
          {/if}
        </section>
      </div>
    {/if}
    {#if browserAvailable}
      <ScreenshotTools active={!browserOnly && section === 'tools'} />
    {/if}
    {#if desktop}
      <Skills active={!browserOnly && section === 'skills'} fontSize={noteFontSize} onZoom={changeNoteFontSize} />
      <Chat active={!browserOnly && section === 'chat'} browserOpen={browserOpen && !updating}
      browserPageOpen={Boolean(browserPageUrl)} {browserTabId} {browserSettings} {systemPrompt} selection={modelSelection}
      config={modelConfig} onSaveConfig={saveChatModel}
      onOpenLink={browserAvailable ? openChatLink : undefined} />{/if}
  </main>
  {#if browserOpen && !browserOnly}
    <PanelDivider column growLeft label="Ширина панели браузера" storageKey="my-simple-ai-browser-width"
      minWidth={browserMinWidth} maxWidth={browserMaxWidth} readMouse={readBrowserResizeMouse}
      bind:width={() => browserWidth, (value) => preferredBrowserWidth = value} />
  {/if}
  {#if browserAvailable}
    <BrowserPanel bind:this={browserPanel} open={browserOpen} suspended={updating} onClose={closeBrowser} bind:currentUrl={browserPageUrl} bind:activeTab={browserTabId} />
  {/if}
  {#if draggedFolder}
    <div class="folder-drag-preview" aria-hidden="true" style:left={dragPreview.x + 'px'} style:top={dragPreview.y + 'px'}>
      <Icon name="folder" size={17} />
      <span>{draggedFolder.split('/').at(-1)}</span>
    </div>
  {/if}
</div>
