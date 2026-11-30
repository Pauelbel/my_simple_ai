<script lang="ts">
  import { Channel, invoke } from '@tauri-apps/api/core'
  import { onDestroy, onMount, tick, untrack } from 'svelte'
  import { isBrowserRequest, parseBrowserSteps, type BrowserStep } from './browser-intent'
  import DeleteDialog from './DeleteDialog.svelte'
  import ChatMarkdown from './ChatMarkdown.svelte'
  import Icon from './Icon.svelte'
  import UserMessage from './UserMessage.svelte'
  import { asksAboutPage, conversationTitle, loadChatHistory, newConversation, parseChatHistory, saveChatHistory, type ChatMessage as Message } from './chat-history'
  import { providers, type ModelSelection } from './model-config'

  let { active, browserOpen, browserPageOpen, browserTabId, selection, onModelSettings, onOpenLink }: {
    active: boolean
    browserOpen: boolean
    browserPageOpen: boolean
    browserTabId: string
    selection: ModelSelection | null
    onModelSettings: () => void
    onOpenLink?: (url: string) => boolean
  } = $props()
  type PageSnapshot = { url: string; title: string; text: string; buttons: string[] }
  type StepResult = { count: number; names: string[]; state: PageSnapshot | null }
  type TokenUsage = { input: number | null; output: number | null }
  type ModelReply = { message: Message; usage: TokenUsage | null }

  const tokenFormat = new Intl.NumberFormat('ru-RU')
  const encoder = new TextEncoder()
  const estimateTokens = (text: string) => Math.ceil(encoder.encode(text).length / 4) + 4

  let group = $state(loadChatHistory())
  let historyReady = $state(false)
  let historyDiskWritable = false
  let historyDiskFailed = $state(false)
  let scope = $derived(selection
    ? JSON.stringify([selection.id, selection.connection.provider, selection.connection.server, selection.model]) : 'browser')
  let conversation = $derived(group?.chats.find(chat => chat.id === group?.selectedId))
  type LiveRequest = {
    token: string; question: Message; stage: string; text: string
    started: number; updated: number; modelStarted: boolean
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
  let composer = $state<HTMLTextAreaElement>()
  let canSend = $derived(draft.trim() && !sending && (isBrowserRequest(draft.trim()) || selection !== null))

  let estimated = $derived(
    messages.reduce((total, message) => total + (message.modelScope === scope && !message.interrupted ? estimateTokens(message.content) : 0), 0)
    + (!sending && draft.trim() && !isBrowserRequest(draft.trim()) ? estimateTokens(draft.trim()) : 0)
  )

  $effect(() => {
    if (active && historyReady && !group) {
      const chat = newConversation()
      group = { selectedId: chat.id, chats: [chat] }
    }
  })

  onMount(() => {
    void invoke<unknown>('load_app_data', { kind: 'chatHistory' }).then(data => {
      const saved = parseChatHistory(data)
      if (saved) group = saved
      else if (data !== null) throw new Error('Invalid chat history')
      historyDiskWritable = true
    }).catch(() => { historyDiskFailed = true }).finally(() => { historyReady = true })
  })

  $effect(() => {
    if (!historyReady || !group) return
    saveFailed = !saveChatHistory(group)
    if (historyDiskWritable) {
      void invoke('save_app_data', { kind: 'chatHistory', data: { all: $state.snapshot(group) } })
        .then(() => { historyDiskFailed = false })
        .catch(() => { historyDiskFailed = true })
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
    else onModelSettings()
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
    void browserTabId
    void browserOpen
    browserEpoch += 1
  })

  async function runBrowserSteps(id: string, token: string, tabId: string, epoch: number, steps: BrowserStep[]) {
    const lines: string[] = []
    const sameTab = () => browserOpen && browserTabId === tabId && browserEpoch === epoch
    for (const [index, action] of steps.entries()) {
      if (pending[id]?.token !== token) break
      if (!sameTab()) {
        lines.push('Сценарий остановлен: активная вкладка изменилась.')
        break
      }
      try {
        const labels = { find: 'поиск', highlight: 'подсветка', click: 'нажатие', fill: 'ввод текста', select: 'выбор варианта', scroll: 'прокрутка', read: 'чтение', clear: 'снятие подсветки' }
        pending[id].stage = `Браузер · шаг ${index + 1} из ${steps.length} · ${labels[action.kind]}`
        pending[id].updated = Date.now()
        const result = await invoke<StepResult>('browser_step', { tabId, action })
        if (pending[id]?.token !== token) break
        const summary = summarizeStep(action, result)
        lines.push(steps.length > 1 ? `${index + 1}. ${summary}` : summary)
        pending[id].text = lines.join('\n')
        if (!sameTab()) {
          lines.push('Сценарий остановлен: активная вкладка изменилась.')
          break
        }
        if (!result.state && action.kind !== 'clear' && action.kind !== 'scroll') {
          lines.push('Состояние страницы пока недоступно.')
          break
        }
      } catch (error) {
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

  function cancelNative(token: string) {
    return invoke('stop_model_chat', { requestId: token })
  }

  function retainPartial(chat: typeof conversation, live: LiveRequest) {
    if (!chat || !live.text) return
    chat.messages = [...chat.messages, { ...live.question, interrupted: true },
      { role: 'assistant', content: live.text, local: live.question.local, modelScope: live.question.modelScope, interrupted: true }]
  }

  function stop(id: string) {
    const live = pending[id]
    if (!live) return
    delete pending[id]
    retainPartial(group?.chats.find(chat => chat.id === id), live)
    errors[id] = live.question.local ? 'Сценарий остановлен. Уже начатый шаг мог выполниться.' : 'Запрос остановлен. Можно изменить сообщение и отправить снова.'
    if (live.modelStarted) void cancelNative(live.token).catch(() => {
      if (!pending[id] && errors[id]) errors[id] = 'Приём ответа остановлен. Сервер не подтвердил отмену запроса.'
    })
    void tick().then(() => { if (conversation?.id === id) composer?.focus() })
  }

  onDestroy(() => {
    for (const live of Object.values(pending)) {
      if (live.modelStarted) void cancelNative(live.token).catch(() => {})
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
    const local = isBrowserRequest(intent)
    const tab = browserTabId
    const epoch = browserEpoch
    const hasPage = browserOpen && browserPageOpen && Boolean(tab)
    const readPage = !local && hasPage && asksAboutPage(intent, chat.pageTopic)
    if (local && !hasPage) {
      errors[id] = 'Откройте страницу в панели браузера.'
      return
    }
    const steps = local ? parseBrowserSteps(intent) : null
    if (local && !steps) {
      errors[id] = 'Уточните действие и подписи элементов. Например, «Нажми ссылку „Каталог“, затем найди кнопку „Фильтр“». До 8 шагов.'
      return
    }
    const currentSelection = selection
    if (!local && !currentSelection) return
    const question: Message = local ? { role: 'user', content, local: true }
      : { role: 'user', content, modelScope: currentScope }
    const request = [...chat.messages, question]
    const token = crypto.randomUUID()
    const started = Date.now()
    pending[id] = { token, question, text: '', stage: readPage ? 'Читаю страницу' : 'Отправляю запрос', started, updated: started, modelStarted: false }
    const current = () => pending[id]?.token === token
    delete errors[id]
    void scrollToEnd()
    try {
      let result: ModelReply
      let usedPage = false
      if (steps) {
        const content = await runBrowserSteps(id, token, tab, epoch, steps)
        result = { message: { role: 'assistant', content, local: true }, usage: null }
      } else if (currentSelection) {
        const { connection, model } = currentSelection
        const page = readPage ? await invoke<PageSnapshot>('browser_snapshot', { tabId: tab }) : undefined
        if (!current()) return
        usedPage = Boolean(page)
        const context = request.filter(message => message.modelScope === currentScope && !message.interrupted)
        const progress = new Channel<ModelProgress>()
        progress.onmessage = (event) => {
          if (!current()) {
            if (event.kind === 'waiting') void cancelNative(token).catch(() => {})
            return
          }
          const live = pending[id]
          live.updated = Date.now()
          if (event.kind === 'waiting') live.stage = 'Жду ответа сервера'
          else if (event.kind === 'receiving') live.stage = 'Сервер ответил, жду текст'
          else if (event.kind === 'activity' && !live.text) live.stage = 'Получаю данные от модели, жду текст'
          else if (event.kind === 'delta') {
            const follow = active && conversation?.id === id && transcript && transcript.scrollHeight - transcript.scrollTop - transcript.clientHeight < 64
            live.stage = 'Получаю ответ'
            live.text += event.text
            if (follow) void scrollToEnd()
          }
        }
        pending[id].modelStarted = true
        result = await invoke<ModelReply>('model_chat', { connection, model, messages: context, page, requestId: token, progress })
        if (current() && capacityByThread[currentScope] == null && connection.provider === 'ollama') {
          void refreshCapacity(currentSelection, currentScope)
        }
      } else {
        return
      }
      if (!current()) return
      chat.messages = [...request, local ? result.message : { ...result.message, modelScope: currentScope }]
      chat.draft = ''
      chat.pageTopic = local ? hasPage && browserTabId === tab && browserEpoch === epoch : usedPage
      if (!local) {
        usageByThread[id] = result.usage
      }
    } catch (error) {
      if (current()) {
        retainPartial(chat, pending[id])
        errors[id] = String(error)
      }
    } finally {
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
    group = next
    if (pending[id]?.modelStarted) void cancelNative(pending[id].token).catch(() => {})
    delete pending[id]
    delete errors[id]
    delete usageByThread[id]
    deleteTarget = undefined
    void scrollToEnd()
  }
</script>

<section class="chat" aria-label="Чат с моделью" hidden={!active}>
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
  </aside>
  <div class="chat-content">
  <div class="controls">
    <span class="current-model">{selection ? selection.model : 'Выберите модель в настройках.'}</span>
    <button class="button" onclick={onModelSettings}>Настройки моделей</button>
  </div>
  {#if saveFailed || historyDiskFailed}<p class="status error" role="status">Не удалось записать или прочитать одно из хранилищ истории.</p>{/if}
  {#if historyReady && conversation}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users can scroll the chat history.) -->
  <div class="transcript" role="log" aria-label="Сообщения чата" tabindex="0" bind:this={transcript}>
    {#key conversation.id}
    {#each messages as message, index (index)}
      <article class:user={message.role === 'user'}>
        <strong class="message-author">{message.role === 'user' ? 'Вы' : message.local ? 'Браузер' : message.modelScope === scope && selection ? providers[selection.connection.provider].label : 'Модель'}</strong>
        {#if message.role === 'user'}<UserMessage content={message.content} />
        {:else if message.local}<div class="browser-result">{message.content}</div>
        {:else}<ChatMarkdown content={message.content} {onOpenLink} />{/if}
        {#if message.interrupted && message.role === 'assistant'}<small>Незавершённый ответ</small>{/if}
      </article>
    {/each}
    {/key}
    {#if response?.text}<article class="live-text">{response.text}</article>{/if}
  </div>
  {#if response}
    <div class="request-progress">
      <div><span role="status">{response.stage}</span> · {Math.max(0, Math.floor((now - response.started) / 1000))} с
        {#if now - response.updated >= 15000}<div>Без новых данных {Math.floor((now - response.updated) / 1000)} с</div>{/if}
      </div>
      <button type="button" class="button" onclick={() => stop(conversation!.id)}>Остановить</button>
    </div>
  {/if}
  {#if sendError}<p class="status error" role="status">{sendError}</p>{/if}
  <form class="composer" onsubmit={send}>
    <textarea aria-label="Сообщение" aria-describedby="composer-keys" placeholder={browserOpen ? 'Что на странице?' : 'Введите сообщение'}
      rows="1" bind:this={composer}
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
      <button type="button" class="model-status" class:available={availability === 'available'}
        class:unavailable={availability === 'unavailable' || availability === 'unlisted'}
        title={statusDetail ? `${statusText[availability]}. ${statusDetail}` : statusText[availability]}
        onclick={retryStatus}>
        <span aria-hidden="true" class="status-dot"></span>{statusText[availability]}
      </button>
      {#if selection}
        <span class:over-limit={capacity !== null && estimated >= capacity}
          title="Оценка истории и черновика. Снимок веб-страницы и шаблон модели в оценку не входят.">
          Контекст ≈ {tokenFormat.format(estimated)}
          {#if capacity !== null}/ {tokenFormat.format(capacity)} ток.
          {:else}ток. · лимит неизвестен{/if}
          {#if browserOpen && browserPageOpen} · без страницы{/if}
        </span>
        {#if usage}
          <span title="Токены последнего запроса по данным сервера">Последний ответ сервера:
            {#if usage.input !== null}{tokenFormat.format(usage.input)} вход{/if}
            {#if usage.input !== null && usage.output !== null} · {/if}
            {#if usage.output !== null}{tokenFormat.format(usage.output)} ответ{/if}
          </span>
        {/if}
      {/if}
    </div>
  </form>
  {:else}
    <p class="status">Создайте новый чат, чтобы начать беседу.</p>
  {/if}
  </div>
  <DeleteDialog bind:this={deleteDialog} heading="Удалить чат?" onDelete={deleteChat} />
</section>

<style>
  .chat { min-width: 0; min-height: 0; display: grid; grid-template-columns: clamp(112px, 25%, 176px) minmax(0, 1fr); }
  .chat-content { min-width: 0; min-height: 0; display: flex; flex-direction: column; }

  .chat[hidden] { display: none; }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 8px; border-bottom: 1px solid var(--border); }
  .current-model { color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .request-progress { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 6px; padding: 5px 9px; color: var(--muted); font-size: 12px; }
  .live-text { white-space: pre-wrap; overflow-wrap: anywhere; }
  article small { color: var(--muted); }
  textarea { min-width: 0; border: 1px solid var(--field-border); border-radius: 5px; background: var(--raised); color: var(--text); font: inherit; }
  .transcript { flex: 1; min-height: 0; overflow-y: auto; padding: 12px; }
  .folder-list, .transcript, textarea { scrollbar-width: none; }
  .folder-list::-webkit-scrollbar, .transcript::-webkit-scrollbar, textarea::-webkit-scrollbar {
    display: none; width: 0; height: 0;
  }
  .transcript:focus-visible { outline: 1px solid var(--accent); outline-offset: -1px; }
  article { width: fit-content; max-width: min(90%, 75ch); margin-bottom: 10px; padding: 8px 12px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); font-size: 14px; }
  article:has(:global(.message-markdown :is(h1, h2, h3, h4, h5, h6, blockquote, ul, ol, pre, table))) {
    width: min(90%, 72ch);
  }
  article.user { margin-left: auto; background: var(--raised); }
  .message-author { display: block; margin-bottom: 7px; color: var(--muted); font-size: 12px; }
  .browser-result { white-space: pre-wrap; overflow-wrap: anywhere; }
  .status { margin: 0; padding: 8px 12px; color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  .composer { display: grid; gap: 5px; padding: 8px; border-top: 1px solid var(--border); }
  textarea { display: block; width: 100%; padding: 7px; line-height: 18px; field-sizing: content;
    min-height: 34px; max-height: clamp(72px, 30vh, 240px); overflow-y: auto; resize: none; }
  .composer-meta { display: flex; flex-wrap: wrap; gap: 3px 14px; color: var(--muted); font-size: 11px; }
  .over-limit, .model-status.unavailable { color: var(--danger); }
  .model-status { display: inline-flex; align-items: center; gap: 5px; padding: 1px 4px; border: 0;
    border-radius: 4px; background: none; color: var(--muted); font: inherit; cursor: pointer; }
  .model-status:hover { background: var(--hover); }
  .model-status.available { color: light-dark(#226b38, #79d99b); }
  .status-dot { width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
</style>
