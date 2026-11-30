<script lang="ts">
  import BrowserView from './BrowserView.svelte'
  import Icon from './Icon.svelte'

  let { open, suspended, onClose, currentUrl = $bindable(''), activeTab = $bindable('') }: {
    open: boolean
    suspended: boolean
    currentUrl: string
    activeTab: string
    onClose: () => void
  } = $props()

  type Tab = { id: string; url: string }
  const storageKey = 'my-simple-ai-browser-tabs-v1'
  const maxTabs = 12
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/iu
  const blank = (): Tab => ({ id: crypto.randomUUID(), url: '' })

  function load(): { tabs: Tab[]; selected: string } {
    try {
      const saved = JSON.parse(localStorage.getItem(storageKey) ?? 'null')
      if (Array.isArray(saved?.tabs)) {
        const seen = new Set<string>()
        const tabs: Tab[] = saved.tabs.filter((tab: Tab | null) => {
          if (!tab || typeof tab.id !== 'string' || !uuid.test(tab.id) || seen.has(tab.id)
              || typeof tab.url !== 'string' || (tab.url && !/^https?:\/\//iu.test(tab.url))) return false
          seen.add(tab.id)
          return true
        }).slice(0, maxTabs)
        return { tabs, selected: tabs.find(tab => tab.id === saved.selected)?.id ?? tabs[0]?.id ?? '' }
      }
    } catch {
      // Open an empty tab when browser preferences are unavailable.
    }
    const tab = blank()
    return { tabs: [tab], selected: tab.id }
  }

  const initial = load()
  let tabs = $state<Tab[]>(initial.tabs)
  let selected = $state(initial.selected)
  let current = $derived(tabs.find(tab => tab.id === selected))
  let saveFailed = $state(false)

  $effect(() => {
    activeTab = open ? selected : ''
    currentUrl = open ? current?.url ?? '' : ''
  })

  $effect(() => {
    try {
      localStorage.setItem(storageKey, JSON.stringify({ tabs, selected }))
      saveFailed = false
    } catch {
      saveFailed = true
    }
  })

  export function addTab(url = ''): boolean {
    if (tabs.length >= maxTabs) return false
    const tab = { ...blank(), url }
    tabs.push(tab)
    selected = tab.id
    return true
  }

  export function openBlank() {
    const empty = tabs.find(tab => !tab.url)
    if (empty) selected = empty.id
    else addTab()
  }

  function closeTab(id: string) {
    const at = tabs.findIndex(tab => tab.id === id)
    if (at < 0) return
    tabs.splice(at, 1)
    if (selected === id) selected = tabs[at]?.id ?? tabs[at - 1]?.id ?? ''
  }

  function title(tab: Tab) {
    if (!tab.url) return 'Новая вкладка'
    try { return new URL(tab.url).host } catch { return tab.url }
  }
</script>

<aside class="tabbed-browser" aria-label="Браузер" hidden={!open} inert={suspended}>
  <div class="tab-strip" aria-label="Вкладки браузера">
    <div class="tab-list">
      {#each tabs as tab (tab.id)}
        <div class="tab" class:selected={selected === tab.id}>
          <button type="button" class="tab-title" title={tab.url || title(tab)}
            aria-current={selected === tab.id ? 'true' : undefined} onclick={() => selected = tab.id}>{title(tab)}</button>
          <button type="button" class="tab-close" aria-label={`Закрыть вкладку «${title(tab)}»`}
            title="Закрыть вкладку" onclick={() => closeTab(tab.id)}><Icon name="close" size={12} /></button>
        </div>
      {/each}
    </div>
    <button type="button" class="accent-button" title={tabs.length >= maxTabs ? 'Достигнут лимит вкладок' : 'Новая вкладка'}
      aria-label="Новая вкладка" disabled={tabs.length >= maxTabs} onclick={() => addTab()}><Icon name="plus" size={16} /></button>
    {#if !current}<button type="button" class="accent-button" title="Закрыть браузер" aria-label="Закрыть браузер" onclick={onClose}><Icon name="close" size={12} /></button>{/if}
  </div>
  {#if saveFailed}<p role="status">Не удалось сохранить вкладки.</p>{/if}
  {#if !current}<p class="empty-tabs">Откройте вкладку кнопкой «+».</p>{/if}
  {#each tabs as tab (tab.id)}
    <BrowserView tabId={tab.id} open={open && selected === tab.id} {suspended} {onClose} bind:currentUrl={tab.url} />
  {/each}
</aside>

<style>
  .tabbed-browser { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .tabbed-browser[hidden] { display: none; }
  .tab-strip { flex: 0 0 var(--workspace-header-height); display: flex; align-items: center; gap: 3px; border-bottom: 1px solid var(--border); padding: 2px 4px; }
  .tab-list { min-width: 0; flex: 1; display: flex; align-items: center; gap: 2px; overflow: auto; scrollbar-width: none; }
  .tab { max-width: 160px; min-width: 54px; display: flex; flex: 0 0 auto; align-items: center; border-radius: 4px; }
  .tab.selected { background: var(--selected); }
  .tab-title, .tab-close { padding: 3px 5px; border: 0; border-radius: 4px; background: transparent; font-size: 12px; cursor: pointer; }
  .tab-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tab-close { display: grid; place-items: center; flex: none; color: var(--muted); }
  .tab-close:hover { color: var(--text); }
  .tab-title:hover, .tab-close:hover { background: var(--hover); }
  p { color: var(--muted); font-size: 12px; margin: 8px; }
</style>
