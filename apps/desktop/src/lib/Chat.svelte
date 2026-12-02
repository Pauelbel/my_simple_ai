<script lang="ts">
  import { Channel, invoke } from '@tauri-apps/api/core'
  import { onDestroy, onMount, tick, untrack } from 'svelte'
  import { on } from 'svelte/events'
  import { isBrowserRequest, parseBrowserSteps, type BrowserStep } from './browser-intent'
  import DeleteDialog from './DeleteDialog.svelte'
  import ChatMarkdown from './ChatMarkdown.svelte'
  import ChatTools from './ChatTools.svelte'
  import ContextIndicator from './ContextIndicator.svelte'
  import PanelDivider from './PanelDivider.svelte'
  import AttachmentMenu from './AttachmentMenu.svelte'
  import { attachImage, maxImages, type ChatImage } from './chat-images'
  import Icon from './Icon.svelte'
  import UserMessage from './UserMessage.svelte'
  import { conversationTitle, loadChatHistory, newConversation, parseChatHistory, saveChatHistory, type ChatMessage as Message } from './chat-history'
  import { commands, type BrowserSettings } from './browser-settings'
  import { browserRunRequirements, browserSettingsForTask, requestsPageInspection, requestsTestDraft, runChatTask, type StepResult, type Trace } from './chat-task'
  import { listSkills, readSkill, skillCatalog } from './skills'
  import type { ChatTemperature, ModelConfig, ModelSelection } from './model-config'
  import { shortModelName } from './model-label'

  let { active, browserOpen, browserPageOpen, browserTabId, browserSettings, systemPrompt, selection, config, onSaveConfig, onOpenLink }: {
    active: boolean
    browserOpen: boolean
    browserPageOpen: boolean
    browserTabId: string
    browserSettings: BrowserSettings
    systemPrompt: string | undefined
    selection: ModelSelection | null
    config: ModelConfig
    onSaveConfig: (next: ModelConfig) => Promise<void>
    onOpenLink?: (url: string) => boolean
  } = $props()
  type TokenUsage = { input: number | null; output: number | null }
  type ModelReply = { message: Message; usage: TokenUsage | null }

  const encoder = new TextEncoder()
  const estimateTokens = (text: string) => Math.ceil(encoder.encode(text).length / 4) + 4

  let group = $state(loadChatHistory())
  let historyReady = $state(false)
  let historyDiskWritable = false
  let historyDiskFailed = $state(false)
  let scope = $derived(selection
    ? JSON.stringify([selection.id, selection.connection.provider, selection.connection.server, selection.model]) : 'browser')
  function scopeParts(encoded?: string): string[] {
    try { const value = JSON.parse(encoded ?? 'null'); return Array.isArray(value) && value.length === 4 ? value : [] } catch { return [] }
  }
  function forConnection(message: Message, target: ModelSelection | null) {
    if (!target || message.interrupted || message.local) return false
    const [id, provider, server] = scopeParts(message.modelScope)
    return id === target.id && provider === target.connection.provider && server === target.connection.server
  }
  let liveModels = $state<string[] | null>(null)
  let modelChanging = $state(false)
  let temperature = $state<ChatTemperature>(0.8)
  let chatWidth = $state(0)
  let preferredListWidth = $state(176)
  let maxListWidth = $derived(chatWidth ? Math.max(112, Math.min(340, chatWidth - 230)) : 340)
  let listWidth = $derived(Math.min(preferredListWidth, maxListWidth))
  let conversation = $derived(group?.chats.find(chat => chat.id === group?.selectedId))
  type LiveRequest = {
    token: string; question: Message; stage: string; text: string
    started: number; updated: number; modelRequest?: string; expanded: boolean
    tab?: string; runningAction?: string; trace: Trace[]
  }
  type ModelProgress = { kind: 'waiting' | 'receiving' | 'activity' } | { kind: 'delta'; text: string }
  let pending = $state<Record<string, LiveRequest>>({})
  let errors = $state<Record<string, string>>({})
  let response = $derived(conversation && pending[conversation.id])
  let sending = $derived(Boolean(response))
  let messages = $derived(response ? [...(conversation?.messages ?? []), response.question] : conversation?.messages ?? [])
  let now = $state(Date.now())
  $effect(() => {
    if (!active || !sending) return
    now = Date.now()
    const timer = window.setInterval(() => { now = Date.now() }, 1000)
    return () => window.clearInterval(timer)
  })
  let draft = $derived(conversation?.draft ?? '')
  let sendError = $derived(conversation ? errors[conversation.id] : '')
  let capacityByThread = $state<Record<string, number | null>>({})
  let usageByThread = $state<Record<string, TokenUsage | null>>({})
  let capacity = $derived(capacityByThread[scope] ?? null)
  let usage = $derived(conversation ? usageByThread[conversation.id] ?? null : null)
  let saveFailed = $state(false)
  let deleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let deleteTarget: string | undefined
  let transcript = $state<HTMLDivElement>()
  let chatContent: HTMLDivElement
  let textZoom = $state(0)
  let livePreview = $state<HTMLDivElement>()
  let composer = $state<HTMLTextAreaElement>()
  let adding = $state<Record<string, boolean>>({})
  const discarded = new Set<string>()
  let draftImages = $derived(conversation?.draftImages ?? [])
  let quickRequest = $derived(!draftImages.length && isBrowserRequest(draft.trim()))
  let localSteps = $derived(quickRequest ? parseBrowserSteps(draft.trim()) : null)
  let localIntent = $derived(Boolean(localSteps) || (!selection && quickRequest))
  let canSend = $derived((draft.trim() || draftImages.length) && !sending && !modelChanging && conversation && !adding[conversation.id]
    && (localIntent || (selection !== null && systemPrompt !== undefined)))

  let estimated = $derived(
    messages.reduce((total, message) => total + (forConnection(message, selection) ? estimateTokens(message.content) : 0), 0)
    + (!sending && draft.trim() && !localIntent ? estimateTokens(draft.trim()) : 0)
  )

  $effect(() => {
    if (active && historyReady && !group) {
      const chat = newConversation()
      group = { selectedId: chat.id, chats: [chat] }
    }
  })

  onMount(() => {
    const stopWheelListener = on(chatContent, 'wheel', (event) => {
      if (!event.ctrlKey || event.altKey || event.metaKey || event.deltaY === 0) return
      event.preventDefault()
      textZoom = Math.min(18, Math.max(-4, textZoom + (event.deltaY < 0 ? 2 : -2)))
    }, { passive: false, capture: true })

    void invoke<unknown>('load_app_data', { kind: 'chatHistory' }).then(data => {
      const saved = parseChatHistory(data)
      if (saved) group = saved
      else if (data !== null) throw new Error('Invalid chat history')
      historyDiskWritable = true
    }).catch(() => { historyDiskFailed = true }).finally(() => { historyReady = true })
    return stopWheelListener
  })

  $effect(() => {
    if (!historyReady || !group) return
    saveFailed = !saveChatHistory(group)
    if (historyDiskWritable) {
      const discardImageIds = [...discarded]
      discarded.clear()
      void invoke('save_app_data', { kind: 'chatHistory', data: { all: $state.snapshot(group) }, discardImageIds })
        .then(() => { historyDiskFailed = false })
        .catch(() => { for (const id of discardImageIds) discarded.add(id); historyDiskFailed = true })
    }
  })

  let availability = $state<'missing' | 'checking' | 'available' | 'unavailable' | 'unlisted'>('missing')
  const statusText = {
    missing: 'Модель не выбрана',
    checking: 'Проверяю модель…',
    available: 'Модель доступна',
    unavailable: 'Сервер недоступен',
    unlisted: 'Модель не найдена',
  }
  let statusDetail = $state('')
  let checkGeneration = 0
  let checking = false

  $effect(() => {
    const current = selection
    const currentScope = scope
    liveModels = null
    if (!active || !current) {
      availability = 'missing'
      statusDetail = ''
      return
    }
    availability = 'checking'
    statusDetail = ''
    untrack(() => void checkModel(current, true))
    void refreshCapacity(current, currentScope)
    const timer = window.setInterval(() => void checkModel(current), 20_000)
    return () => {
      window.clearInterval(timer)
      checkGeneration += 1
      checking = false
    }
  })

  async function checkModel(current: ModelSelection, showProgress = false) {
    if (checking) return
    checking = true
    const generation = ++checkGeneration
    if (showProgress) availability = 'checking'
    try {
      const names = await invoke<string[]>('model_list', { connection: current.connection })
      if (generation === checkGeneration) {
        liveModels = names
        availability = names.includes(current.model) ? 'available' : 'unlisted'
        statusDetail = current.model
      }
    } catch (error) {
      if (generation === checkGeneration) {
        availability = 'unavailable'
        statusDetail = String(error)
      }
    } finally {
      if (generation === checkGeneration) checking = false
    }
  }

  function retryStatus() {
    if (selection) void checkModel(selection, true)
  }

  async function addFiles(files: File[]) {
    const chat = conversation
    if (!chat || !files.length || pending[chat.id] || adding[chat.id]) return
    if (files.length + (chat.draftImages?.length ?? 0) > maxImages) {
      errors[chat.id] = 'К сообщению можно добавить до четырёх изображений.'
      return
    }
    adding[chat.id] = true
    delete errors[chat.id]
    try {
      for (const file of files) {
        const image = await attachImage(file)
        if (!group?.chats.some(item => item.id === chat.id)) {
          discarded.add(image.id)
          if (group) group = { ...group }
          break
        }
        chat.draftImages = [...(chat.draftImages ?? []), image]
      }
    } catch (error) {
      if (group?.chats.some(item => item.id === chat.id)) errors[chat.id] = error instanceof Error ? error.message : String(error)
    } finally {
      delete adding[chat.id]
      if (active && conversation?.id === chat.id) composer?.focus()
    }
  }

  function pasteImages(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? [])
    if (!files.length) return
    event.preventDefault()
    void addFiles(files)
  }

  function removeImage(id: string) {
    if (!conversation || sending) return
    delete errors[conversation.id]
    discarded.add(id)
    conversation.draftImages = draftImages.filter(image => image.id !== id)
  }

  async function refreshCapacity(current: ModelSelection, thread: string) {
    try {
      const { connection, model } = current
      capacityByThread[thread] = await invoke<number | null>('model_context', { connection, model })
    } catch {
      capacityByThread[thread] = null
    }
  }

  let browserEpoch = 0
  $effect(() => {
    const tab = browserOpen ? browserTabId : ''
    browserEpoch += 1
    untrack(() => {
      for (const [id, live] of Object.entries(pending)) {
        if (live.tab && live.tab !== tab) stop(id, 'Активная вкладка изменилась.')
      }
    })
  })

  async function runBrowserSteps(id: string, token: string, steps: BrowserStep[], settings: BrowserSettings, execute: (action: BrowserStep) => Promise<StepResult>) {
    const lines: string[] = []
    for (const [index, action] of steps.entries()) {
      const live = pending[id]
      if (live?.token !== token) break
      const label = commands.find(command => command.kind === action.kind)!.label
      try {
        if (index >= settings.budget) {
          const reason = `Лимит действий исчерпан (${settings.budget}). Остальные шаги не выполнены.`
          live.trace.push({ label: 'Лимит', result: reason })
          lines.push(reason)
          break
        }
        live.stage = `Браузер · шаг ${index + 1} из ${steps.length} · ${label}`
        live.updated = Date.now()
        const result = await execute(action)
        if (pending[id]?.token !== token) break
        const summary = summarizeStep(action, result)
        lines.push(steps.length > 1 ? `${index + 1}. ${summary}` : summary)
        live.trace.push({ label, result: summary })
        live.text = lines.join('\n')
        if (!result.state && action.kind !== 'clear' && action.kind !== 'scroll') {
          const reason = 'Состояние страницы пока недоступно.'
          live.trace.push({ label: 'Остановка', result: reason })
          lines.push(reason)
          break
        }
      } catch (error) {
        if (pending[id]?.token !== token) break
        live.trace.push({ label, result: String(error) })
        lines.push(`Остановка на шаге ${index + 1}. ${String(error)}`)
        break
      }
    }
    return lines.join('\n')
  }

  function summarizeStep(action: BrowserStep, { count, names, state }: StepResult): string {
    const target = names[0] ? ` «${names[0].slice(0, 130)}»` : ''
    switch (action.kind) {
      case 'find': return `Найдено элементов: ${count}.${names.length ? ' ' + names.join(' · ').slice(0, 360) : ''}`
      case 'highlight': return `Подсвечено жёлтым. Элементов: ${count}.`
      case 'clear': return count ? `Подсветка снята. Элементов: ${count}.` : 'Активной подсветки нет.'
      case 'click': return `Нажат элемент${target}.${state?.title ? ' Сейчас открыто: ' + state.title + '.' : ''}`
      case 'fill': return `Заполнено поле${target}.`
      case 'select': return `В списке${target} выбран вариант «${action.value}».`
      case 'scroll': return count ? 'Страница прокручена.' : 'Положение страницы не изменилось.'
      case 'read': return state ? [state.title, state.text.slice(0, 1000)].filter(Boolean).join('\n') || 'В видимой области нет текста.' : 'Страница недоступна.'
    }
  }

  async function scrollToEnd() {
    await tick()
    if (transcript) transcript.scrollTop = transcript.scrollHeight
  }

  async function togglePreview(live: LiveRequest) {
    live.expanded = !live.expanded
    if (live.expanded) {
      await tick()
      if (response?.token === live.token && livePreview) livePreview.scrollTop = livePreview.scrollHeight
    }
  }

  function cancelNative(token: string) {
    return invoke('stop_model_chat', { requestId: token })
  }

  function retainPartial(chat: typeof conversation, live: LiveRequest) {
    if (!chat || (!live.text && !live.trace.length)) return
    chat.messages = [...chat.messages, { ...live.question, interrupted: true },
      { role: 'assistant', content: live.text, local: live.question.local, modelScope: live.question.modelScope, interrupted: true,
        trace: live.trace.length ? [...live.trace] : undefined }]
  }

  function stop(id: string, reason = 'Запрос остановлен.') {
    const live = pending[id]
    if (!live) return
    delete pending[id]
    if (live.tab || live.trace.length) live.trace.push({ label: 'Остановка',
      result: live.runningAction ? `${reason} Результат начатого действия «${live.runningAction}» не подтверждён.` : reason })
    retainPartial(group?.chats.find(chat => chat.id === id), live)
    errors[id] = reason
    if (live.modelRequest) void cancelNative(live.modelRequest).catch(() => {
      if (!pending[id] && errors[id]) errors[id] = 'Приём ответа остановлен. Сервер не подтвердил отмену запроса.'
    })
    void tick().then(() => { if (conversation?.id === id) composer?.focus() })
  }

  onDestroy(() => {
    for (const live of Object.values(pending)) {
      if (live.modelRequest) void cancelNative(live.modelRequest).catch(() => {})
    }
    pending = {}
  })

  async function send(event: SubmitEvent) {
    event.preventDefault()
    const content = draft
    const intent = content.trim()
    const chat = conversation
    if (!canSend || !chat) return
    const currentScope = scope
    const id = chat.id
    const local = localIntent
    const tab = browserTabId
    const epoch = browserEpoch
    const hasPage = browserOpen && browserPageOpen && Boolean(tab)
    const settings = $state.snapshot(browserSettings)
    const useBrowser = hasPage && (local || commands.some(command => !settings.disabled.includes(command.kind)))
    const inspectPage = requestsPageInspection(intent)
    const runRequirements = hasPage || inspectPage ? browserRunRequirements(intent) : undefined
    if (local && !hasPage) {
      errors[id] = 'Откройте страницу в панели браузера.'
      return
    }
    const steps = localSteps
    if (local && !steps) {
      errors[id] = 'Уточните действие и подписи элементов или выберите модель для разбора сценария.'
      return
    }
    const currentSelection = selection
    const requestTemperature = temperature
    const requestPrompt = systemPrompt?.trim() ? systemPrompt : ''
    if (!local && !currentSelection) return
    const question: Message = local ? { role: 'user', content, local: true }
      : { role: 'user', content, modelScope: currentScope, images: [...draftImages] }
    const request = [...chat.messages, question]
    const token = crypto.randomUUID()
    const started = Date.now()
    pending[id] = { token, question, text: '', stage: 'Готовлю запрос', started, updated: started, expanded: false,
      tab: useBrowser ? tab : undefined, trace: [] }
    const current = () => pending[id]?.token === token
    const deadline = window.setTimeout(() => {
      if (current()) stop(id, 'Истекли 5 минут на ответ.')
    }, 5 * 60_000)
    const sameTab = () => browserOpen && browserTabId === tab && browserEpoch === epoch
    const checkTab = () => {
      if (!current() || !sameTab()) throw new Error('Активная вкладка изменилась.')
    }
    const execute = async (action: BrowserStep) => {
      checkTab()
      if (browserSettings.disabled.includes(action.kind)) throw new Error('Команда выключена в настройках «Чат и браузер».')
      const live = pending[id]
      live.runningAction = commands.find(command => command.kind === action.kind)!.label
      if (!local) live.stage = 'Браузер · ' + live.runningAction
      live.updated = Date.now()
      try {
        return await invoke<StepResult>('browser_step', { tabId: tab, action })
      } finally {
        live.runningAction = undefined
      }
    }
    delete errors[id]
    void scrollToEnd()
    try {
      let result: ModelReply
      if (steps) {
        const content = await runBrowserSteps(id, token, steps, settings, execute)
        result = { message: { role: 'assistant', content, local: true }, usage: null }
      } else if (currentSelection) {
        const { connection, model } = currentSelection
        const context = request.filter(message => forConnection(message, currentSelection)).map(message => ({
          role: message.role, content: message.content, images: message.images?.map(image => image.id),
        }))
        let recoveryUsed = false
        let iterations = 0
        let remainingTokens = 65_536
        async function recover(reason: string) {
          if (!current() || recoveryUsed || iterations >= 32 || remainingTokens <= 0) return false
          recoveryUsed = true
          const live = pending[id]
          live.stage = 'Повторяю запрос после зацикливания'
          live.trace.push({ label: 'Восстановление', result: reason })
          await new Promise(resolve => window.setTimeout(resolve, 750))
          return current()
        }
        const requestModel = async (taskInstructions?: string, observation?: string, previous?: string, retry = false) => {
          if (++iterations > 32) throw new Error('Достигнут лимит обращений к модели.')
          if (remainingTokens <= 0) throw new Error('Достигнут общий лимит токенов ответа.')
          const maxOutputTokens = Math.min(4096, remainingTokens)
          remainingTokens -= maxOutputTokens
          const modelRequest = crypto.randomUUID()
          const live = pending[id]
          live.modelRequest = modelRequest
          const last = context[context.length - 1]
          const correction = 'Начни ответ заново и кратко. Избегай повторяющихся фрагментов.'
          const instructions = taskInstructions && retry ? taskInstructions + '\n' + correction : taskInstructions ?? requestPrompt
          const messages = [
            ...(instructions ? [{ role: 'system', content: instructions }] : []),
            ...context.slice(0, -1),
          ]
          if (taskInstructions && previous) {
            messages.push(last, { role: 'assistant', content: previous },
              { role: 'user', content: 'Результат шага и текущее состояние приложения. Продолжи исходную задачу.\n' + observation })
          } else {
            let content = last.content
            if (taskInstructions) content += '\n\nСостояние приложения (JSON):\n' + observation
            else if (retry) content += '\n\n' + correction
            messages.push({ ...last, content })
          }
          const progress = new Channel<ModelProgress>()
          progress.onmessage = (event) => {
            if (!current() || live.modelRequest !== modelRequest) {
              if (!current() && event.kind === 'waiting') void cancelNative(modelRequest).catch(() => {})
              return
            }
            live.updated = Date.now()
            if (event.kind === 'waiting') live.stage = 'Жду ответа сервера'
            else if (event.kind === 'receiving') live.stage = 'Сервер ответил, жду текст'
            else if (event.kind === 'activity' && !live.text) live.stage = 'Получаю данные от модели, жду текст'
            else if (event.kind === 'delta') {
              live.stage = 'Модель генерирует ответ'
              if (taskInstructions) return
              const preview = active && conversation?.id === id && live.expanded ? livePreview : undefined
              const follow = preview && preview.scrollHeight - preview.scrollTop - preview.clientHeight < 32
              live.text += event.text
              if (follow) void tick().then(() => { if (livePreview === preview) preview.scrollTop = preview.scrollHeight })
            }
          }
          try {
            const reply = await invoke<ModelReply>('model_chat', { connection, model, messages,
              temperature: retry ? 0 : taskInstructions ? Math.min(requestTemperature, 0.3) : requestTemperature,
              structured: Boolean(taskInstructions), maxOutputTokens, requestId: modelRequest, progress })
            if (reply.usage?.output != null) remainingTokens += Math.max(0, maxOutputTokens - reply.usage.output)
            return reply
          } finally {
            live.modelRequest = undefined
          }
        }
        const ask = async (system?: string, observation?: string, previous?: string) => {
          try { return await requestModel(system, observation, previous) }
          catch (error) {
            if (String(error) !== 'Модель повторяет один и тот же фрагмент.' || !await recover(String(error))) throw error
            pending[id].text = ''
            return await requestModel(system, observation, undefined, true)
          }
        }
        const skills = await listSkills().catch(error => {
          if (current()) pending[id].trace.push({ label: 'Каталог навыков', result: String(error) })
          return []
        })
        if (!current()) return
        const catalog = skillCatalog(intent, skills, useBrowser || /навык|шаблон/iu.test(intent))
        if (useBrowser || catalog.length || runRequirements) {
          let usage: TokenUsage | null = null
          const content = await runChatTask({
            systemPrompt: requestPrompt,
            browser: useBrowser ? { settings: browserSettingsForTask(settings, intent), step: execute } : undefined,
            inspectPage,
            draftsTest: requestsTestDraft(intent),
            runRequirements,
            skills: catalog,
            loadSkill: readSkill,
            alive: () => current() && (!useBrowser || sameTab()),
            record: (label, result) => pending[id].trace.push({ label, result }),
            recover,
            ask: async (system, observation, previous) => {
              const reply = await ask(system, observation, previous)
              usage = reply.usage
              return reply.message.content
            },
          })
          if (content === undefined || !current()) return
          result = { message: { role: 'assistant', content }, usage }
        } else {
          result = await ask()
        }
        if (current() && capacityByThread[currentScope] == null && connection.provider === 'ollama') {
          void refreshCapacity(currentSelection, currentScope)
        }
      } else {
        return
      }
      if (!current()) return
      const trace = pending[id].trace
      chat.messages = [...request, { ...result.message, modelScope: local ? undefined : currentScope,
        trace: trace.length ? [...trace] : undefined }]
      chat.draft = ''
      chat.draftImages = []
      if (!local) {
        usageByThread[id] = result.usage
      }
    } catch (error) {
      if (current()) {
        if (useBrowser || pending[id].trace.length) pending[id].trace.push({ label: 'Остановка', result: String(error) })
        retainPartial(chat, pending[id])
        errors[id] = String(error)
      }
    } finally {
      window.clearTimeout(deadline)
      if (current()) {
        delete pending[id]
        if (active && conversation?.id === id) {
          await scrollToEnd()
          if (active && conversation?.id === id && !pending[id]) composer?.focus()
        }
      }
    }
  }

  async function newChat() {
    const chat = newConversation()
    group = { selectedId: chat.id, chats: [...(group?.chats ?? []), chat] }
    await tick()
    composer?.focus()
  }

  function selectChat(id: string) {
    if (group) group.selectedId = id
    void scrollToEnd()
  }

  function askDelete(id: string, title: string) {
    deleteTarget = id
    void deleteDialog?.open(`Беседа «${title}» будет удалена вместе с сообщениями и черновиком.`)
  }

  function deleteChat() {
    if (!deleteTarget || !group) return
    const id = deleteTarget
    const current = group
    const index = current?.chats.findIndex(chat => chat.id === id) ?? -1
    if (index < 0) return
    const chats = current.chats.filter(chat => chat.id !== id)
    const selectedId = current.selectedId === id ? chats[index]?.id ?? chats[index - 1]?.id ?? '' : current.selectedId
    const next = { selectedId, chats }
    if (!saveChatHistory(next) && !historyDiskWritable) throw new Error('Не удалось сохранить список бесед.')
    for (const image of [...(current.chats[index].draftImages ?? []), ...current.chats[index].messages.flatMap(message => message.images ?? [])]) discarded.add(image.id)
    group = next
    const modelRequest = pending[id]?.modelRequest
    if (modelRequest) void cancelNative(modelRequest).catch(() => {})
    delete pending[id]
    delete errors[id]
    delete usageByThread[id]
    deleteTarget = undefined
    void scrollToEnd()
  }
</script>

{#snippet attachments(images: ChatImage[], editable: boolean)}
  <div class="attachments" aria-label={editable ? 'Прикреплённые изображения' : 'Изображения в сообщении'}>
    {#each images as image (image.id)}
      <div class="attachment" title={image.name}>
        {#if image.preview}<img src={image.preview} alt={image.name} />{/if}
        <span>{image.name}</span>
        {#if editable}<button type="button" title="Убрать изображение" aria-label={'Убрать ' + image.name}
          onclick={() => removeImage(image.id)}><Icon name="close" size={12} /></button>{/if}
      </div>
    {/each}
  </div>
{/snippet}

<section class="chat" aria-label="Чат с моделью" hidden={!active}
  bind:clientWidth={chatWidth} style:--chat-list-width={`${listWidth}px`}>
  <aside class="folder-panel" aria-label="Список чатов">
    <div class="panel-heading">
      <strong>Чаты</strong>
      <button class="accent-button" title="Новый чат" aria-label="Новый чат" disabled={!historyReady} onclick={newChat}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#each group?.chats ?? [] as chat, index (chat.id)}
        {@const title = conversationTitle(chat, index)}
        <div class="note-row list-item-with-action collection-row" class:active={conversation?.id === chat.id}>
          <button class="folder-root" title={title} aria-current={conversation?.id === chat.id ? 'true' : undefined}
            onclick={() => selectChat(chat.id)}><Icon name="chat" size={17} /><span>{title}</span></button>
          <button class="list-delete" type="button" title="Удалить чат" aria-label={`Удалить чат «${title}»`}
            onclick={() => askDelete(chat.id, title)}><Icon name="trash" size={14} /></button>
        </div>
      {/each}
    </div>
    <PanelDivider bind:width={() => listWidth, (value) => preferredListWidth = value}
      minWidth={112} maxWidth={maxListWidth} storageKey="my-simple-ai-chat-list-width" label="Ширина списка чатов" />
  </aside>
  <div class="chat-content" bind:this={chatContent} style:--chat-text-zoom={`${textZoom}px`}>
  {#if saveFailed || historyDiskFailed}<p class="status error" role="status">Не удалось записать или прочитать одно из хранилищ истории.</p>{/if}
  {#if historyReady && conversation}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users can scroll the chat history.) -->
  <div class="transcript" role="log" aria-label="Сообщения чата" tabindex="0" bind:this={transcript}>
    <div class="transcript-messages">
    {#key conversation.id}
    {#each messages as message, index (index)}
      {@const modelId = scopeParts(message.modelScope)[3]}
      <article class:user={message.role === 'user'}>
        <strong class="message-author" title={message.role === 'assistant' && !message.local ? modelId : undefined}>{message.role === 'user' ? 'Вы' : message.local ? 'Браузер' : shortModelName(modelId || 'Модель')}</strong>
        {#if message.role === 'user'}<UserMessage content={message.content} />
        {:else if message.local}<div class="browser-result">{message.content}</div>
        {:else}<ChatMarkdown content={message.content} {onOpenLink} />{/if}
        {#if message.images?.length}{@render attachments(message.images, false)}{/if}
        {#if message.trace?.length}
          <details class="task-trace">
            <summary>Ход работы · {message.trace.length}</summary>
            <ol>
              {#each message.trace as step}<li><strong>{step.label}</strong> · {step.result}</li>{/each}
            </ol>
          </details>
        {/if}
        {#if message.interrupted && message.role === 'assistant'}<small>Незавершённый ответ</small>{/if}
      </article>
    {/each}
    {/key}
    {#if response?.question.local && response.text}<article class="live-text">{response.text}</article>{/if}
    </div>
  </div>
  {#if response}
    <div class="request-progress">
      <div>
        {#if response.question.local}<span role="status">{response.stage}</span>
        {:else}
          <button type="button" class="progress-toggle" class:expanded={response.expanded}
            aria-expanded={response.expanded} aria-controls={'preview-' + response.token}
            title={response.expanded ? 'Свернуть ход ответа' : 'Развернуть ход ответа'}
            onclick={() => response && togglePreview(response)}>
            <Icon name="chevron" size={14} /><span role="status">{response.stage}</span>
          </button>
        {/if}
        · {Math.max(0, Math.floor((now - response.started) / 1000))} с
        {#if response.question.modelScope && response.question.modelScope !== scope} · {scopeParts(response.question.modelScope)[3]}{/if}
        {#if now - response.updated >= 15000}<div>Без новых данных {Math.floor((now - response.updated) / 1000)} с</div>{/if}
      </div>
      <button type="button" class="button" onclick={() => stop(conversation!.id)}>Остановить</button>
    </div>
    {#if !response.question.local}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users can scroll the streamed answer.) -->
      <div id={'preview-' + response.token} class="live-preview" role="region" aria-label="Промежуточный ответ"
        tabindex="0" hidden={!response.expanded} bind:this={livePreview}>
        {#if response.expanded}{response.text || 'Текст ответа ещё не поступил.'}{/if}
      </div>
    {/if}
  {/if}
  {#if sendError}<p class="status error" role="status">{sendError}</p>{/if}
  {#if draftImages.length && !selection && !sending}
    <p class="status" role="status">{config.profiles.length ? 'Выберите модель в поле сообщения, чтобы отправить изображение.' : 'Добавьте подключение в настройках моделей, чтобы отправить изображение.'}</p>
  {/if}
  {#if adding[conversation.id]}<p role="status" class="status">Прикрепляю изображения…</p>{/if}
  <form class="composer" onsubmit={send}>
      {#if !sending && draftImages.length}{@render attachments(draftImages, true)}{/if}
      <textarea aria-label="Сообщение" aria-describedby="composer-keys" placeholder={draftImages.length ? 'Подпись к изображению (необязательно)' : browserPageOpen ? 'Что на странице?' : 'Введите сообщение'}
        rows="1" bind:this={composer} onpaste={pasteImages}
        value={sending ? '' : draft} disabled={sending}
        oninput={(event) => { if (conversation) conversation.draft = event.currentTarget.value }}
        onkeydown={(event) => {
          if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
            event.preventDefault()
            event.currentTarget.form?.requestSubmit()
          }
        }}></textarea>
    <div class="composer-meta">
      <span id="composer-keys" hidden>Enter — отправить · Shift+Enter — новая строка</span>
      {#if active}
        {#key conversation.id}
          <AttachmentMenu disabled={Boolean(sending || adding[conversation.id])} onFiles={addFiles} />
        {/key}
      {/if}
      <div class="model-controls">
        {#if active}<ChatTools {config} {selection} {liveModels} bind:temperature bind:changing={modelChanging} onSave={onSaveConfig} />{/if}
        <button type="button" class="model-status" class:available={availability === 'available'}
          class:unavailable={availability === 'unavailable' || availability === 'unlisted'}
          aria-label={statusText[availability]} disabled={!selection}
          title={[statusText[availability], statusDetail, selection ? 'Нажмите, чтобы проверить ещё раз' : ''].filter(Boolean).join('. ')}
          onclick={retryStatus}>
          <span aria-hidden="true" class="status-dot">{availability === 'unavailable' || availability === 'unlisted' ? '!' : ''}</span>
        </button>
      </div>
      <button class="send-message" type="submit" disabled={!canSend} title="Отправить сообщение" aria-label="Отправить сообщение">
        <Icon name="send" size={16} />
      </button>
      <ContextIndicator used={estimated} limit={capacity} usage={selection ? usage : null} />
    </div>
  </form>
  {:else}
    <p class="status">Создайте новый чат, чтобы начать беседу.</p>
  {/if}
  </div>
  <DeleteDialog bind:this={deleteDialog} heading="Удалить чат?" onDelete={deleteChat} />
</section>

<style>
  .task-trace { margin-top: 8px; font-size: .85em; overflow-wrap: anywhere; }
  .task-trace summary { cursor: pointer; color: var(--muted); }
  .task-trace ol { margin: 6px 0 0; padding-inline-start: 22px; }
  .chat { min-width: 0; min-height: 0; display: grid; grid-template-columns: var(--chat-list-width) minmax(0, 1fr); }
  .chat-content {
    --message-width: 52rem;
    --message-gutter: max(12px, calc((100% - var(--message-width)) / 2));
    min-width: 0; min-height: 0; display: flex; flex-direction: column;
  }

  .chat[hidden] { display: none; }
  .attachments { display: flex; flex-wrap: wrap; gap: 5px; padding: 5px 8px; }
  .attachment { position: relative; display: grid; width: min(88px, 100%); align-content: start; padding: 3px; border: 1px solid var(--border); background: var(--raised); border-radius: 5px; }
  .attachment img { width: 100%; height: 48px; object-fit: contain; }
  .attachment span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 11px; }
  .attachment button { display: grid; place-items: center; min-height: 18px; min-width: 18px; padding: 0; position: absolute; right: 1px; top: 1px; border: 1px solid var(--border); border-radius: 4px; background: var(--surface); color: var(--text); cursor: pointer; }
  .attachment button:hover { background: var(--hover); }
  .request-progress { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 6px; padding: 5px var(--message-gutter); color: var(--muted); font-size: 12px; }
  .progress-toggle { display: inline-flex; gap: 4px; align-items: center; vertical-align: middle; padding: 3px 4px; border: 0; border-radius: 4px; background: transparent; color: var(--text); font: inherit; cursor: pointer; }
  .progress-toggle:hover { background: var(--hover); }
  .progress-toggle.expanded :global(svg) { transform: rotate(90deg); }
  .live-preview { min-height: 0; max-height: min(24vh, 14rem); margin: 0 var(--message-gutter) 5px; padding: 7px 10px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; border-left: 2px solid var(--border); color: var(--text); background: var(--surface); font-size: calc(13px + var(--chat-text-zoom)); }
  .live-text { white-space: pre-wrap; overflow-wrap: anywhere; }
  article small { color: var(--muted); }
  .transcript { flex: 1; min-height: 0; overflow-y: auto; padding: 12px; }
  .transcript-messages {
    display: grid;
    grid-template-columns: 1fr minmax(0, min(100%, var(--message-width))) 1fr;
  }
  .folder-list, .transcript, .live-preview, textarea { scrollbar-width: none; }
  .folder-list::-webkit-scrollbar, .transcript::-webkit-scrollbar, .live-preview::-webkit-scrollbar, textarea::-webkit-scrollbar {
    display: none; width: 0; height: 0;
  }
  .transcript:focus-visible, .live-preview:focus-visible { outline: 1px solid var(--accent); outline-offset: -1px; }
  article { grid-column: 2; width: fit-content; max-width: 95%; margin-bottom: 10px; padding: 8px 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); font-size: calc(14px + var(--chat-text-zoom)); }
  article:has(:global(.message-markdown :is(h1, h2, h3, h4, h5, h6, blockquote, ul, ol, pre))) {
    width: 95%;
  }
  article:has(:global(.message-markdown .markdown-table)) {
    grid-column: 1 / -1;
    justify-self: center;
    width: min(100%, 72rem);
    max-width: 100%;
  }
  article.user { margin-left: auto; background: var(--raised); }
  .message-author { display: block; margin-bottom: 7px; color: var(--muted); font-size: calc(12px + var(--chat-text-zoom)); }
  .browser-result { white-space: pre-wrap; overflow-wrap: anywhere; }
  .status { margin: 0; padding: 8px 12px; color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  .composer { container-type: inline-size; display: grid; gap: 3px; margin: 4px var(--message-gutter) 12px; padding: 6px; border-radius: 9px; background: var(--raised); }
  textarea { display: block; width: 100%; min-width: 0; padding: 7px 6px; border: 0; border-radius: 4px; background: transparent; color: var(--text); font: inherit; font-size: calc(1em + var(--chat-text-zoom)); line-height: calc(18px + var(--chat-text-zoom)); field-sizing: content;
    min-height: 36px; max-height: clamp(72px, 30vh, 240px); overflow-y: auto; resize: none; }
  textarea:focus-visible { outline: 1px solid var(--accent); outline-offset: -1px; }
  .composer-meta { display: flex; align-items: center; gap: 3px; min-width: 0; color: var(--muted); }
  .model-controls { display: inline-flex; align-items: center; min-width: 0; }
  .send-message { display: grid; place-items: center; flex: none; width: 28px; height: 28px; padding: 0; margin-left: auto; border: 0; border-radius: 5px; background: var(--accent); color: var(--bg); cursor: pointer; }
  .send-message:hover:enabled { filter: brightness(light-dark(.86, 1.12)); }
  .send-message:focus-visible { outline-color: var(--text); }
  .send-message:disabled { background: var(--surface); color: var(--muted); opacity: .5; cursor: default; }
  .model-status.unavailable { color: var(--danger); }
  .model-status { display: inline-grid; place-items: center; flex: none; width: 24px; height: 24px; padding: 0; border: 0;
    border-radius: 4px; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  .model-status:hover { background: var(--hover); }
  .model-status.available { color: var(--success); }
  .status-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
  .unavailable .status-dot { width: 13px; height: 13px; border: 1px solid currentColor; background: transparent; text-align: center; font-size: 10px; font-weight: bold; line-height: 11px; }
</style>
