<script lang="ts">
  import { createChatPlugin, type ChatModel, type ChatSkill, type ChatStorage, type Conversation } from './chat.mjs'

  type Memory = {
    getContext(prompt: string): string | Promise<string>
    observe?(turn: { prompt: string; answer: string }): void | Promise<void>
  }
  let { model, memory, storage }: { model?: ChatModel; memory?: Memory; storage?: ChatStorage } = $props()
  const scope = $props.id()
  let plugin = $state.raw<ReturnType<typeof createChatPlugin>>()
  let chats = $state<Conversation[]>([])
  let skills = $state<ChatSkill[]>([])
  let current = $state('')
  let selected = $derived(chats.find(chat => chat.id === current))
  let skillId = $state('')
  let editingSkill = $state('')
  let skillName = $state('')
  let skillText = $state('')
  let useMemory = $state(false)
  let sending = $state(false)
  let error = $state('')
  let notice = $state('')
  let deleteDialog: HTMLDialogElement
  let deletion = $state<{ kind: 'chat' | 'skill'; id: string } | null>(null)

  function message(reason: unknown) {
    return reason instanceof Error ? reason.message : String(reason)
  }

  function refresh() {
    if (!plugin) return
    chats = plugin.listConversations()
    skills = plugin.listSkills()
    if (!chats.some(chat => chat.id === current)) current = chats.at(-1)?.id ?? ''
    if (!skills.some(skill => skill.id === skillId)) skillId = ''
  }

  function act(doIt: () => void) {
    error = ''
    notice = ''
    try {
      doIt()
      refresh()
    } catch (reason) { error = message(reason) }
  }

  function initialize() {
    try {
      plugin = createChatPlugin({
        storage: storage ?? globalThis.localStorage,
        model: request => {
          if (!model) throw Error('Подключи и выбери модель для ответа.')
          return model(request)
        },
      })
      refresh()
    } catch (reason) { error = message(reason) }
  }
  initialize()

  function editDraft(text: string) {
    if (!selected || !plugin) return
    selected.draft = text
    try {
      plugin.saveDraft(selected.id, text)
      error = ''
    } catch (reason) { error = message(reason) }
  }

  function selectSkillForEdit(id: string) {
    editingSkill = id
    const skill = skills.find(item => item.id === id)
    skillName = skill?.name ?? ''
    skillText = skill?.text ?? ''
  }

  function saveSkill(event: SubmitEvent) {
    event.preventDefault()
    if (!plugin) return
    act(() => {
      if (!plugin) return
      const id = editingSkill || 'skill-' + globalThis.crypto.randomUUID()
      plugin.saveSkill({ id, name: skillName, text: skillText })
      editingSkill = id
      notice = 'Навык сохранён.'
    })
  }

  function requestDelete(kind: 'chat' | 'skill', id: string) {
    deletion = { kind, id }
    deleteDialog.showModal()
  }

  function confirmDelete(event: SubmitEvent) {
    event.preventDefault()
    const item = deletion
    if (!item || !plugin) return
    act(() => {
      if (item.kind === 'chat') plugin?.deleteConversation(item.id)
      else {
        plugin?.deleteSkill(item.id)
        if (editingSkill === item.id) selectSkillForEdit('')
      }
      deleteDialog.close()
      deletion = null
    })
  }

  async function send(event: SubmitEvent) {
    event.preventDefault()
    if (!plugin || !selected || !model || sending || !selected.draft.trim()) return
    const id = selected.id
    const prompt = selected.draft
    const chosenSkill = skillId || undefined
    const chosenMemory = useMemory ? memory : undefined
    sending = true
    error = ''
    notice = ''
    try {
      const context = await chosenMemory?.getContext(prompt)
      const answer = await plugin.reply(id, prompt, { skillId: chosenSkill, context: chosenMemory === memory && useMemory ? context : undefined })
      refresh()
      if (chosenMemory && chosenMemory === memory && useMemory) {
        try { await chosenMemory.observe?.({ prompt, answer }) }
        catch { /* Memory is optional; the reply was already saved. */ }
      }
    } catch (reason) { error = message(reason) }
    finally { sending = false }
  }

  function title(chat: Conversation, index: number) {
    return (chat.messages.find(item => item.role === 'user')?.content ?? chat.draft)
      .replace(/\s+/gu, ' ').trim().slice(0, 54) || ('Диалог ' + (index + 1))
  }
</script>

<section class="settings-card chat-preview" aria-labelledby={scope + '-title'}>
  <h2 id={scope + '-title'}>Чат и навыки</h2>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if notice}<p role="status">{notice}</p>{/if}
  <p>История, черновики и навыки хранятся на этом устройстве. Для ответа нужна выбранная локальная модель.</p>

  <div class="topline">
    <label for={scope + '-conversation'}>Диалог</label>
    <select id={scope + '-conversation'} value={current} disabled={!chats.length}
      aria-describedby={scope + '-chat-help'}
      onchange={(event) => { current = event.currentTarget.value; error = ''; notice = '' }}>
      {#if !chats.length}<option value="">Нет диалогов</option>{/if}
      {#each chats as chat, index (chat.id)}<option value={chat.id}>{title(chat, index)}</option>{/each}
    </select>
    <button class="button" type="button" title="Открыть пустой диалог и сохранить его на этом устройстве."
      disabled={!plugin} onclick={() => act(() => { current = plugin?.createConversation() ?? '' })}>Новый диалог</button>
    {#if selected}
      <button class="button delete" type="button" title="Подтвердить удаление переписки и черновика этого диалога."
        disabled={sending} onclick={() => requestDelete('chat', current)}>Удалить диалог</button>
    {/if}
  </div>
  <p id={scope + '-chat-help'}>Выбери беседу, чтобы вернуться к её истории и черновику.</p>

  {#if selected}
    <div class="transcript" aria-label="История диалога" aria-live="polite">
      {#each selected.messages as item}
        <div class="turn">
          <strong>{item.role === 'user' ? 'Ты' : 'Модель'}</strong>
          <div class="message">{item.content}</div>
        </div>
      {:else}
        <p>В этом диалоге ещё нет сообщений.</p>
      {/each}
    </div>

    <form class="compose" onsubmit={send}>
      <label for={scope + '-draft'}>Сообщение</label>
      <textarea id={scope + '-draft'} value={selected.draft} maxlength="24000" rows="3"
        aria-describedby={scope + '-draft-help'} oninput={event => editDraft(event.currentTarget.value)}></textarea>
      <p id={scope + '-draft-help'}>Черновик сохраняется при вводе. При ошибке ответа текст останется здесь.</p>
      <label for={scope + '-attach-skill'}>Навык для ответа</label>
      <select id={scope + '-attach-skill'} value={skillId} aria-describedby={scope + '-attach-help'}
        onchange={event => skillId = event.currentTarget.value}>
        <option value="">Без навыка</option>
        {#each skills as skill (skill.id)}<option value={skill.id}>{skill.name}</option>{/each}
      </select>
      <p id={scope + '-attach-help'}>Передаётся только выбранный навык и только вместе с этим запросом.</p>
      {#if memory}
        <label class="memory-check">
          <input type="checkbox" bind:checked={useMemory} aria-describedby={scope + '-memory-help'} />
          Использовать память в этой беседе
        </label>
        <p id={scope + '-memory-help'}>Приложит подходящие факты к запросу и предложит памяти сохранить новые факты из сообщения.</p>
      {/if}
      {#if !model}<p role="status">Чтобы получить ответ, выбери модель в настройках «Модели». Историю и навыки можно открыть без неё.</p>{/if}
      <button class="button primary" type="submit" title="Передать сообщение и историю текущей беседы выбранной локальной модели."
        disabled={!model || sending || !selected.draft.trim()}>
        {sending ? 'Жду ответ…' : 'Отправить'}
      </button>
    </form>
  {/if}
</section>

<section class="settings-card chat-preview" aria-labelledby={scope + '-skills-title'}>
  <h2 id={scope + '-skills-title'}>Навыки</h2>
  <p>Навык — это текстовая инструкция для модели, например «Отвечай кратко». Команды и действия он не запускает.</p>
  <label for={scope + '-edit-skill'}>Редактировать навык</label>
  <select id={scope + '-edit-skill'} title="Выбери сохранённый навык для правки или создай новый." value={editingSkill} onchange={event => selectSkillForEdit(event.currentTarget.value)}>
    <option value="">Новый навык</option>
    {#each skills as skill (skill.id)}<option value={skill.id}>{skill.name}</option>{/each}
  </select>
  <form class="compose" onsubmit={saveSkill}>
    <label for={scope + '-skill-name'}>Название навыка</label>
    <input id={scope + '-skill-name'} title="Это название появится в списке навыков. Например, краткий ответ."
      bind:value={skillName} maxlength="120" placeholder="Например, краткий ответ" required />
    <label for={scope + '-skill-text'}>Инструкция</label>
    <textarea id={scope + '-skill-text'} title="Эту инструкцию модель получит при выборе навыка. Например, отвечай в двух предложениях."
      bind:value={skillText} maxlength="24000" rows="3" placeholder="Например, отвечай в двух предложениях." required></textarea>
    <div class="topline">
      <button class="button" type="submit" title="Сохранить название и инструкцию на этом устройстве."
        disabled={!plugin || !skillName.trim() || !skillText.trim()}>Сохранить навык</button>
      {#if editingSkill}<button class="button delete" type="button" title="Открыть подтверждение удаления выбранного навыка."
        onclick={() => requestDelete('skill', editingSkill)}>Удалить навык</button>{/if}
    </div>
  </form>
</section>

<dialog bind:this={deleteDialog} aria-labelledby={scope + '-delete-title'}>
  <form class="compose" onsubmit={confirmDelete}>
    <h2 id={scope + '-delete-title'}>{deletion?.kind === 'skill' ? 'Удалить навык?' : 'Удалить диалог?'}</h2>
    <p>{deletion?.kind === 'skill' ? 'Инструкция будет удалена из списка навыков.' : 'Сообщения и черновик этого диалога будут удалены.'}</p>
    <div class="topline">
      <button class="button delete" type="submit">Удалить</button>
      <button class="button" type="button" onclick={() => deleteDialog.close()}>Отмена</button>
    </div>
  </form>
</dialog>

<style>
  .chat-preview, .compose, .transcript { display: grid; gap: .55rem; }
  .chat-preview + .chat-preview { margin-top: .75rem; }
  .topline { display: flex; align-items: center; flex-wrap: wrap; gap: .55rem; }
  .topline select { flex: 1 1 8rem; }
  .compose > .button { justify-self: start; }
  input:not([type=checkbox]), select, textarea {
    min-width: 0;
    max-width: 100%;
    padding: .3rem .45rem;
    color: var(--text);
    background: var(--surface-2);
    border: 1px solid var(--field-border);
    border-radius: var(--control-radius);
    font: inherit;
  }
  textarea { resize: vertical; }
  h2, p { margin: 0; }
  h2 { font-size: 15px; }
  p { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  .error, .delete:hover { color: var(--danger); }
  .memory-check { display: flex; gap: .35rem; align-items: center; }
  .transcript { min-width: 0; max-height: 20rem; overflow: auto; }
  .turn { padding: .45rem; border: 1px solid var(--field-border); border-radius: var(--control-radius); }
  .message { white-space: pre-wrap; overflow-wrap: anywhere; }
  dialog { max-width: min(28rem, calc(100vw - 2rem)); color: var(--text); background: var(--surface-2); border: 1px solid var(--field-border); }
</style>
