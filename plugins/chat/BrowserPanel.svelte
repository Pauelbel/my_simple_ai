<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte'
  import Icon from '../../apps/src/lib/Icon.svelte'
  import type { PluginUI } from '../plugin-ui'
  import type { Tabs } from './chat.mjs'
  import type { BrowserStep } from './browser-intent'
  import type { StepResult } from './chat-task'
  import { blobUrl } from './chat-images'

  type Frame = {unchanged?:boolean;url:string;screen:string;result:StepResult}
  let {request,initial,save,close,active = $bindable(''),firstUrl=''}: {
    request:PluginUI['request']; initial?:Tabs; save:(tabs:Tabs)=>void; close:()=>void; active:string; firstUrl?:string
  } = $props()
  const blank = () => ({id:crypto.randomUUID().replaceAll('-',''),url:''})
  const restored = untrack(() => initial?.tabs?.filter(tab => /^[a-f0-9]{32}$/.test(tab.id) &&
    (!tab.url || /^https?:\/\//.test(tab.url) && URL.canParse(tab.url))).slice(0,12))
  let tabs = $state(restored?.length ? restored : [blank()])
  let selected = $state(untrack(() => tabs.find(tab=>tab.id===initial?.selected)?.id ?? tabs[0].id))
  let current = $derived(tabs.find(tab=>tab.id===selected)!)
  let address = $state(untrack(() => current.url))
  let screen = $state('')
  let problem = $state('')
  let busy = $state(false)
  let viewport: HTMLButtonElement
  let field: HTMLInputElement
  let revision = 0
  export function revisionId() {return revision}
  let running = 0
  const opened = new Set<string>()
  let timer: ReturnType<typeof setTimeout>
  let destroyed = false
  function persist() {
    const safe = tabs.map(({id,url}) => {
      const parsed = url && new URL(url)
      return {id,url:parsed ? parsed.origin + parsed.pathname : ''}
    })
    save({tabs:safe,selected})
  }
  function clear() {
    revision++
    active = ''
    if (screen) URL.revokeObjectURL(screen)
    screen = ''
    problem = ''
    busy = false
    clearTimeout(timer)
  }
  onDestroy(() => {
    destroyed = true
    clear()
    if (opened.size || running) void request('shutdown',{}).catch(()=>{})
  })
  function schedule() {
    clearTimeout(timer)
    if (!destroyed && active) timer=setTimeout(() => {
      if (!running && !document.hidden) void perform('view')
      else schedule()
    },900)
  }
  async function perform(action:string, extra:Record<string,unknown>={}):Promise<StepResult|undefined> {
    const tab = selected
    const epoch = revision
    const loading = ['navigate','back','forward','reload'].includes(action)
    if (loading) busy=true
    running++
    clearTimeout(timer)
    try {
      const response = await request<Frame>(action,{...extra,tab,hasScreen:!!screen,width:viewport.clientWidth,height:viewport.clientHeight})
      if (destroyed || epoch!==revision || selected!==tab) return
      if (response?.unchanged && action==='view') return
      if (!response?.screen || !/^https?:\/\//.test(response.url)) throw Error('Обновите страницу.')
      if (screen) URL.revokeObjectURL(screen)
      screen = blobUrl(response.screen,'image/jpeg')
      opened.add(tab)
      if (current.url !== response.url || loading) {
        address=current.url=response.url
        persist()
      }
      active=tab
      if (action!=='view') problem=''
      return response.result
    } catch (e) {
      if (epoch===revision) {
        problem = String(e)
        if(loading || action==='view') active=''
      }
      if(action==='step') throw e
    } finally {
      running--
      if (epoch===revision && loading) busy=false
      if (!running) schedule()
    }
  }
  export async function step(ui:BrowserStep,disabled:string[],tab:string) {
    if (!active || active!==tab || busy) throw Error('Откройте нужную вкладку и повторите команду.')
    const result = await perform('step',{ui,disabled})
    if (!result) throw Error('Вкладка изменилась.')
    return result
  }
  function navigate() {
    const raw=address.trim()
    try {
      const url=new URL(/^[a-z][\w+.-]*:/i.test(raw) && !/^localhost:\d/i.test(raw) ? raw : 'https://'+raw)
      if(!/^https?:$/.test(url.protocol)||url.username||url.password) throw Error()
      clear()
      void perform('navigate',{url:url.href})
    } catch { problem='Введите адрес HTTP или HTTPS без логина и пароля.' }
  }
  function choose(id:string) {
    clear()
    selected=id
    address=current.url
    persist()
    if(opened.has(id)) void perform('view')
    else if(address) navigate()
    else void tick().then(()=>field?.focus())
  }
  export function addTab(url='') {
    if (tabs.length>=12) return false
    const tab=blank()
    tabs.push(tab)
    choose(tab.id)
    if(url){address=url; navigate()}
    return true
  }
  function remove(id:string) {
    const index=tabs.findIndex(t=>t.id===id)
    tabs.splice(index,1)
    if(opened.delete(id) || busy) void request('close',{tab:id}).catch(()=>{})
    if(!tabs.length) tabs.push(blank())
    if(selected===id) choose(tabs[Math.min(index,tabs.length-1)].id)
    else persist()
  }
  function key(event:KeyboardEvent) {
    if (!active || event.metaKey || event.ctrlKey || event.altKey || event.key==='Tab') return
    event.preventDefault()
    void perform('key',event.key.length===1 ? {text:event.key} : {key:event.key})
  }
  function pointer(event:PointerEvent) {
    if(!active || event.button!==0) return
    viewport.focus()
    const rect=viewport.getBoundingClientRect()
    void perform('pointer',{x:event.clientX-rect.left,y:event.clientY-rect.top})
  }
  $effect(() => {
    if (!viewport) return
    untrack(() => {
      if(firstUrl && current.url) addTab(firstUrl)
      else if(firstUrl || address) {address=firstUrl || address; navigate()}
      else field?.focus()
    })
  })
</script>

<aside class="tabbed-browser" aria-label="Браузер">
  <div class="tab-strip" aria-label="Вкладки браузера">
    <div class="tab-list">
      {#each tabs as tab (tab.id)}
        {@const title = tab.url ? new URL(tab.url).host : 'Новая вкладка'}
        <div class="tab" class:selected={selected===tab.id}>
          <button type="button" class="tab-title" title={tab.url || title} aria-current={selected===tab.id?'true':undefined} onclick={()=>choose(tab.id)}>{title}</button>
          <button type="button" class="tab-close" aria-label={'Закрыть вкладку «'+title+'»'} title="Закрыть вкладку" onclick={()=>remove(tab.id)}><Icon name="close" size={12}/></button>
        </div>
      {/each}
    </div>
    <button class="accent-button" type="button" disabled={tabs.length>=12} title="Новая вкладка" aria-label="Новая вкладка" onclick={()=>addTab()}><Icon name="plus" size={16}/></button>
  </div>
  <form onsubmit={event=>{event.preventDefault();navigate()}}>
    {#each [['back','Назад'],['forward','Вперёд'],['reload','Обновить страницу']] as [action,label]}
      <button type="button" class="accent-button" disabled={busy || !active} aria-label={label} title={label} onclick={()=>{revision++; void perform(action)}}><Icon name={action} size={14}/></button>
    {/each}
    <input class="control-field" bind:this={field} aria-label="Адрес страницы" placeholder="Введите адрес" bind:value={address} title="Например, https://example.org. Нажмите Enter, чтобы перейти."/>
    <button type="button" class="accent-button" title="Закрыть браузер" aria-label="Закрыть браузер" onclick={close}><Icon name="close" size={14}/></button>
  </form>
  {#if problem}<p role="alert">{problem}</p>{/if}
  <button type="button" class="viewport" aria-label="Страница в Edge" bind:this={viewport}
    onpointerdown={pointer} onkeydown={key} onwheel={e=>{if(active && !running) void perform('wheel',{dy:e.deltaY})}}>
    {#if screen}<img src={screen} alt="Содержимое активной вкладки" draggable="false"/>
    {:else if !problem}<span role="status">{busy?'Открываю страницу…':'Введите адрес и нажмите Enter. Затем напишите в чате «Прочитай страницу».'}</span>{/if}
  </button>
</aside>

<style>
  .tabbed-browser { border-left:1px solid var(--border); min-width: 0; min-height: 0; display: flex; flex-direction: column; }

  .tab-strip { flex: 0 0 var(--workspace-header-height); display: flex; align-items: center; gap: 3px; border-bottom: 1px solid var(--border); padding: 2px 4px; }
  .tab-list { min-width: 0; flex: 1; display: flex; align-items: center; gap: 2px; overflow: auto; scrollbar-width: none; }
  .tab { max-width: 160px; min-width: 54px; display: flex; flex: 0 0 auto; align-items: center; border-radius: 4px; }
  .tab.selected { background: var(--selected); }
  .tab-title, .tab-close { min-height:24px; padding: 3px 5px; border: 0; border-radius: 4px; background: transparent; font-size: 12px; cursor: pointer; }
  .tab-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tab-close { display: grid; place-items: center; flex: none; color: var(--muted); }
  .tab-close:hover { color: var(--text); }
  .tab-title:hover, .tab-close:hover { background: var(--hover); }
  p { color: var(--muted); font-size: 12px; margin: 8px; }
  .tab-close { min-width:24px; }
  form {display:flex; align-items:center; gap:2px; padding:4px; border-bottom:1px solid var(--border);}
  input {flex:1; min-width:0; font-size:12px;}
  .viewport {border:0; padding:0; background:var(--surface-2); color:var(--muted); font-size:12px; flex:1; min-height:0; position:relative; overflow:hidden;}
  img {width:100%; height:100%; display:block; user-select:none;}
  [role=alert] {color:var(--danger); overflow-wrap:anywhere; max-height:100px; overflow:auto;}
</style>
