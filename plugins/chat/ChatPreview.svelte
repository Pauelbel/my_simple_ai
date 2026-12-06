<script lang="ts">
  import { tick } from 'svelte'
  import Icon from '../../apps/src/lib/Icon.svelte'
  import PanelDivider from '../../apps/src/lib/PanelDivider.svelte'
  import ChatMarkdown from './ChatMarkdown.svelte'
  import { createChatPlugin, type ChatModel, type ChatSkill, type ChatStorage, type Conversation } from './chat.mjs'

  import type { PluginUI } from '../plugin-ui'
  import AttachmentMenu from './AttachmentMenu.svelte'
  import Thumbnail from './Thumbnail.svelte'
  import { attachImage, maxImages } from './chat-images'
  import BrowserPanel from './BrowserPanel.svelte'
  import BrowserSettings from './BrowserSettings.svelte'
  import { defaultBrowserSettings, commands } from './browser-settings'
  import { isBrowserRequest, parseBrowserSteps, type BrowserStep } from './browser-intent'
  import { summarizeStep } from './steps'
  import { browserRunRequirements, browserSettingsForTask, requestsPageInspection, requestsTestDraft, type StepResult } from './chat-task'
  import type { runChatTask as Task } from './chat-task'

  type Memory = {
    getContext(prompt: string): string | Promise<string>
    observe?(turn: { prompt: string; answer: string }): void | Promise<void>
  }
  let { model, memory, storage, request, runChatTask, pythonDraftIssue, view = 'preview', modelName = '' }: { request?:PluginUI['request']; runChatTask?:typeof Task; pythonDraftIssue?:(markdown:string)=>Promise<string|undefined>; view?: 'settings' | 'workspace' | 'preview'; modelName?: string; model?: ChatModel; memory?: Memory; storage?: ChatStorage } = $props()
  const scope = $props.id()
  let plugin = $state.raw<ReturnType<typeof createChatPlugin>>()
  let chats = $state<Conversation[]>([])
  let skills = $state<ChatSkill[]>([])
  let listWidth = $state(176)
  let browser = $state<BrowserPanel>()
  let showBrowser = $state(false)
  let firstUrl = $state('')
  let tab = $state('')
  let settings = $state.raw(defaultBrowserSettings)
  let adding = $state(false)
  let trace = $state<string[]>([])
  let approval = $state<HTMLDialogElement>()!
  let question = $state('')
  let generation = 0
  let composer = $state<HTMLTextAreaElement>()
  let transcript = $state<HTMLDivElement>()
  async function choose(id: string) {
    if (!plugin) return
    act(() => {
      plugin!.selectConversation(id)
      generation++
      current = id
      useMemory = false
      skillId = ''
    })
    await tick()
    composer?.focus()
  }

  function newChat() {
    generation++
    act(() => { current = plugin!.createConversation(); useMemory = false; skillId = '' })
    void tick().then(() => composer?.focus())
  }

  $effect(() => {
    if (selected && transcript) {
      const count = selected.messages.length
      if (count) void tick().then(() => { if (transcript) transcript.scrollTop = transcript.scrollHeight })
    }
  })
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
      const prefs = plugin.browser()
      if (prefs && Number.isInteger(prefs.budget) && prefs.budget>=1 && prefs.budget<=24 && Array.isArray(prefs.disabled)) settings=prefs
      current = plugin.selectedConversation()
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

  let attachments = $derived(selected?.draftImages ?? [])
  let quick = $derived(!attachments.length && selected && isBrowserRequest(selected.draft.trim()) ? parseBrowserSteps(selected.draft.trim()) : null)
  let canSend = $derived(!adding && !sending && !!selected && (!!selected.draft.trim() || !!attachments.length) && (!!model || !!quick))

  function toggleBrowser() {
    generation++
    firstUrl=''
    tab=''
    showBrowser=!showBrowser
  }
  function openLink(url:string) {
    if(browser) return browser.addTab(url)
    firstUrl=url
    showBrowser=true
    return true
  }
  async function addFiles(files:File[]) {
    if(!request || !selected || !plugin || adding || sending || !files.length) return
    if(files.length+attachments.length>maxImages){error='Можно прикрепить до четырёх изображений.'; return}
    const id=selected.id
    adding=true
    error=''
    try {
      const photos=[...(plugin.getConversation(id).draftImages ?? [])]
      for(const file of files) photos.push(await attachImage(file,request))
      plugin.setImages(id,photos)
      refresh()
    } catch(e) {error=message(e)}
    finally {adding=false}
  }
  function removePhoto(id:string) {
    if(!adding && !sending && selected) act(()=>plugin?.setImages(current,attachments.filter(photo=>photo.id!==id)))
  }
  function paste(event:ClipboardEvent) {
    const files=Array.from(event.clipboardData?.files ?? [])
    if (files.length && request) {event.preventDefault(); void addFiles(files)}
  }
  async function confirmStep(text:string) {
    question=text
    approval.returnValue=''
    return new Promise<boolean>(resolve=>{
      approval.onclose=()=>resolve(approval.returnValue==='ok')
      approval.showModal()
    })
  }
  function browserReply(id:string, prompt:string, steps:BrowserStep[]|null):ChatModel {
    const identity=tab
    const epoch=generation
    const view=browser?.revisionId()
    const alive=()=>!!identity && identity===tab && view===browser?.revisionId() && current===id && epoch===generation && !!browser
    const config=browserSettingsForTask(settings,prompt)
    let last:StepResult|undefined
    let stopped=false
    async function execute(action:BrowserStep) {
      if (!alive() || stopped) throw Error('Вкладка или диалог изменились. Повторите запрос.')
      if (config.disabled.includes(action.kind)) throw Error('Команда выключена в настройках чата.')
      if (!steps && 'target' in action && ['click','fill','select'].includes(action.kind)) {
        const target=last?.state?.elements.find(item=>item.id===action.target.id)
        const label=commands.find(c=>c.kind===action.kind)?.label
        const detail='value' in action ? ' — '+action.value : ''
        if (!target || !await confirmStep(label+' · '+target.label+detail+' ('+last?.state?.url+')') || !alive()) {
          stopped=true
          throw Error('Действие отменено.')
        }
      }
      last=await browser!.step(action,config.disabled,identity)
      return last
    }
    return async ({messages})=>{
      if(!alive()) throw Error('Откройте браузер кнопкой с глобусом и введите адрес страницы.')
      if(steps) {
        if(steps.length>config.budget) throw Error('Превышен лимит действий. Разделите запрос или измените лимит в настройках чата.')
        if(steps.some(s=>config.disabled.includes(s.kind))) throw Error('Команда выключена в настройках чата.')
        for (const step of steps) trace.push(summarizeStep(step,await execute(step)))
        return trace.join('\n')
      }
      if(!model || !runChatTask) throw Error('Для анализа страницы выберите модель.')
      const ask=model
      const answer=await runChatTask({
        systemPrompt:messages.filter(m=>m.role==='system').map(m=>m.content).join('\n'),
        browser:{settings:config,step:execute}, inspectPage:requestsPageInspection(prompt),
        checkDraft:requestsTestDraft(prompt)?pythonDraftIssue:undefined,runRequirements:browserRunRequirements(prompt),
        skills:[], loadSkill:async()=>{throw Error('Выберите навык в чате.')},
        alive:()=>alive()&&!stopped, record:(label,result)=>trace.push(label+' · '+result),
        recover:async()=>true,
        ask:(system,context,previous)=>ask({messages:[
          {role:'system',content:system}, {role:'user',content:prompt},
          ...(previous?[{role:'assistant' as const,content:previous}]:[]),
          {role:'user',content:context},
        ]}),
      })
      if(!answer || !alive() || stopped) throw Error('Выполнение остановлено. Проверьте вкладку и повторите запрос.')
      return answer
    }
  }

  async function send(event: SubmitEvent) {
    event.preventDefault()
    if (!plugin || !selected || !canSend) return
    const id = selected.id
    const prompt = selected.draft
    const chosenSkill = skillId || undefined
    const browsing = !!quick || !!tab && !attachments.length && (isBrowserRequest(prompt) || requestsPageInspection(prompt) || !!browserRunRequirements(prompt) || requestsTestDraft(prompt))
    const respond = browsing ? browserReply(id,prompt,quick) : model
    const chosenMemory = useMemory && !browsing && !attachments.length ? memory : undefined
    trace=[]
    sending = true
    error = ''
    notice = ''
    try {
      const context = await chosenMemory?.getContext(prompt)
      const answer = await plugin.reply(id, prompt, { respond, skillId: chosenSkill, context: chosenMemory === memory && useMemory ? context : undefined })
      refresh()
      if (chosenMemory && chosenMemory === memory && useMemory) {
        try { await chosenMemory.observe?.({ prompt, answer }) }
        catch { /* Memory is optional; the reply was already saved. */ }
      }
    } catch (reason) { error = message(reason) }
    finally { sending = false; trace=[] }
  }

  function title(chat: Conversation, index: number) {
    return (chat.messages.find(item => item.role === 'user')?.content ?? chat.draft)
      .replace(/\s+/gu, ' ').trim().slice(0, 54) || ('Чат ' + (index + 1))
  }
</script>

{#if view !== 'settings'}
<section class="chat" class:split={showBrowser} aria-label="Чат с моделью" style:--list-width={listWidth + 'px'}>
  <aside class="folder-panel" aria-label="Список чатов">
    <div class="panel-heading">
      <h2>Чаты</h2>
      <button class="accent-button" type="button" title="Новый чат" aria-label="Новый диалог"
        disabled={!plugin} onclick={newChat}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#each chats as chat, index (chat.id)}
        {@const label = title(chat, index)}
        <div class="note-row list-item-with-action" class:active={current === chat.id}>
          <button class="folder-root" title={label} aria-current={current === chat.id ? 'true' : undefined}
            onclick={() => choose(chat.id)}><Icon name="chat" size={17} /><span>{label}</span></button>
          <button class="list-delete" type="button" title="Удалить чат" aria-label={'Удалить чат «' + label + '»'}
            disabled={sending} onclick={() => requestDelete('chat', chat.id)}><Icon name="trash" size={14} /></button>
        </div>
      {/each}
    </div>
    <PanelDivider bind:width={listWidth} minWidth={112} maxWidth={320} label="Ширина списка чатов" />
  </aside>
  <div class="chat-content">
    {#if request}
      <div class="chat-tools">
        <button type="button" class="accent-button" class:active={showBrowser} aria-pressed={showBrowser}
          aria-label={showBrowser?'Скрыть браузер':'Открыть браузер'} title={showBrowser?'Скрыть браузер':'Открыть браузер'} onclick={toggleBrowser}>
          <Icon name="globe" size={16}/>
        </button>
      </div>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if selected}
      <div class="transcript" role="log" aria-label="Сообщения чата" bind:this={transcript}>
        {#each selected.messages as item}
          {#if item.role === 'user'}
            <div class="question">{item.content}
              {#if item.images?.length && request}
                <div class="attachments">{#each item.images as image (image.id)}<Thumbnail {image} {request}/>{/each}</div>
              {/if}
            </div>
          {:else}
            <div class="answer"><ChatMarkdown content={item.content} onOpenLink={request ? openLink : undefined} /></div>
          {/if}
        {/each}
      </div>
      {#if trace.length}<p role="status">{trace.at(-1)}</p>{/if}
      {#if !model && !quick}<p role="status">Чтобы получить ответ, выбери модель в настройках «Модели». Историю и навыки можно открыть без неё.</p>{/if}
      <form class="message-box" onsubmit={send}>
        {#if request && attachments.length}
          <div class="attachments">{#each attachments as image (image.id)}<Thumbnail {image} {request} remove={()=>removePhoto(image.id)}/>{/each}</div>
        {/if}
        <textarea aria-label="Сообщение" onpaste={paste} placeholder={attachments.length?'Подпись к изображению (необязательно)':tab?'Что на странице?':'Напишите сообщение…'} bind:this={composer}
          title="Enter отправляет сообщение, Shift + Enter переносит строку" value={selected.draft} maxlength="24000" rows="3"
          onkeydown={event => {
            if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
              event.preventDefault()
              event.currentTarget.form?.requestSubmit()
            }
          }} oninput={event => editDraft(event.currentTarget.value)}></textarea>
        <div class="topline">
          {#if request}<AttachmentMenu disabled={adding || sending} onFiles={addFiles}/>{/if}
          {#if modelName}<span class="model-name" title={modelName}>{modelName}</span>{/if}
          {#if skills.length}
            <select aria-label="Навык для ответа" title="Добавить выбранную инструкцию к сообщению" bind:value={skillId}>
              <option value="">Без навыка</option>
              {#each skills as skill (skill.id)}<option value={skill.id}>{skill.name}</option>{/each}
            </select>
          {/if}
          {#if memory}
            <label class="memory-check" title="Добавлять подходящие факты к запросу и запоминать новые факты из беседы">
              <input type="checkbox" bind:checked={useMemory} /> Использовать память
            </label>
          {/if}
          <button class="button primary send" type="submit" title="Отправить сообщение" aria-label="Отправить"
            disabled={!canSend}>{#if sending}Жду ответ…{:else}<Icon name="send" size={16} />{/if}</button>
        </div>
      </form>
    {:else}
      <div class="empty"><button class="button" disabled={!plugin} onclick={newChat}><Icon name="plus" size={15} /> Новый чат</button></div>
    {/if}
  </div>
  {#if showBrowser && request && plugin}
    <BrowserPanel bind:this={browser} {request} {firstUrl} initial={plugin.tabs()} save={tabs=>plugin?.setTabs(tabs)} close={toggleBrowser} bind:active={tab}/>
  {/if}
</section>
<dialog bind:this={approval} aria-label="Действие в браузере">
  <form method="dialog" class="compose">
    <h2>Разрешить действие модели?</h2><p>{question}</p>
    <div class="topline"><button class="button" value="cancel">Отмена</button><button class="button primary" value="ok">Разрешить</button></div>
  </form>
</dialog>
{/if}

{#if view !== 'workspace'}
<section class="settings-card chat-preview" aria-labelledby={scope + '-skills-title'}>
  <h2 id={scope + '-skills-title'}>Навыки</h2>
  {#if view === 'settings' && error}<p class="error" role="alert">{error}</p>{/if}
  {#if notice}<p role="status">{notice}</p>{/if}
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
{#if request}
  <BrowserSettings {settings} onSave={async next=>{plugin?.setBrowser(next);settings=next}} />
{/if}
{/if}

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
  .chat-preview, .compose { display: grid; gap: .55rem; }
  .topline { display: flex; align-items: center; flex-wrap: wrap; gap: .55rem; }
  .topline select { flex: 1 1 8rem; }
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
  .chat { display:grid; grid-template-columns:var(--list-width) minmax(0,1fr); min-height:0; height:100%; }
  .chat.split {grid-template-columns:min(var(--list-width),20%) minmax(0,1fr) minmax(320px,45%);}
  .chat-tools {display:flex; justify-content:flex-end; height:24px; flex:none;}
  .chat-tools .active {background:var(--selected); color:var(--text);}
  .attachments {display:flex; gap:6px; overflow:auto; max-width:100%; padding:4px 0; white-space:normal;}
  .message-box {min-width:0;}
  .message-box textarea::placeholder {color:var(--muted);opacity:1;}
  .panel-heading h2 { font-size:12px; font-weight:600; }
  .chat-content { min-width:0; min-height:0; display:flex; flex-direction:column; gap:8px; padding:10px 14px; }
  .empty { display:grid; place-items:center; flex:1; }
  .transcript { flex:1; min-height:0; overflow:auto; padding:4px 6px; font-size:14px; overflow-wrap:anywhere; }
  .question { white-space:pre-wrap; background:var(--surface-2); border-radius:8px; width:fit-content; max-width:85%; margin:6px 0 14px auto; padding:8px 12px; }
  .answer { margin-bottom:18px; --chat-text-zoom:0px; }
  .message-box { border:1px solid var(--field-border); border-radius:var(--field-radius); background:var(--surface); padding:7px 9px; }
  .message-box textarea { width:100%; border:0; background:transparent; resize:none; font-size:14px; }
  .message-box:focus-within { border-color:var(--accent); }
  .message-box textarea:focus-visible { outline:none; }
  .message-box:has(textarea:focus-visible) { box-shadow:0 0 0 1px var(--accent); }
  .message-box .topline { font-size:12px; color:var(--muted); }
  .topline .model-name { max-width:40%; white-space:nowrap; text-overflow:ellipsis; overflow:hidden; }
  .send { margin-left:auto; padding:4px 7px; }
  .chat ~ .chat-preview { margin-top:10px; }
  dialog { max-width: min(28rem, calc(100vw - 2rem)); color: var(--text); background: var(--surface-2); border: 1px solid var(--field-border); }
</style>
