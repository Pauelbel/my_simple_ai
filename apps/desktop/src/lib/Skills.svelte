<script lang="ts">
  import { onMount } from 'svelte'
  import Icon from './Icon.svelte'
  import MarkdownEditor from './MarkdownEditor.svelte'
  import { listSkills, readSkill, saveSkill, type Skill } from './skills'

  let { active, fontSize, onZoom }: { active: boolean; fontSize: number; onZoom: (increase: boolean) => void } = $props()
  let catalog = $state<Skill[]>([])
  let draft = $state<Skill>()
  let markdown = $state('')
  let initialMarkdown = $state('')
  let saved = $state<Skill>()
  let savedBody = $state('')
  let editor = $state<ReturnType<typeof MarkdownEditor>>()
  let busy = $state(false)
  let backRequested = $state(false)
  let error = $state('')
  let dirty = $derived(Boolean(draft && (draft.name !== (saved?.name ?? '')
    || draft.description !== (saved?.description ?? '') || markdown !== savedBody)))

  async function refresh() {
    busy = true
    error = ''
    try { catalog = await listSkills() }
    catch (failure) { error = String(failure) }
    finally { busy = false }
  }

  onMount(() => { void refresh() })

  async function open(skill?: Skill) {
    busy = true
    error = ''
    try {
      initialMarkdown = markdown = savedBody = skill ? await readSkill(skill.id) : ''
      saved = skill
      draft = skill ? { ...skill } : { id: crypto.randomUUID(), name: '', description: '' }
    } catch (failure) { error = String(failure) }
    finally { busy = false }
  }

  function close() {
    draft = undefined
    backRequested = false
    error = ''
  }

  async function save(returnToList: boolean) {
    if (!draft || busy) return
    const skill = { ...draft, name: draft.name.trim(), description: draft.description.trim() }
    const body = editor?.readMarkdown() ?? markdown
    busy = true
    error = ''
    try {
      await saveSkill(skill, body)
      saved = skill
      savedBody = body
      catalog = [...catalog.filter(item => item.id !== skill.id), skill].sort((a, b) => a.name.localeCompare(b.name, 'ru'))
      if (returnToList) close()
      else if (draft) { draft = { ...skill }; markdown = body }
    } catch (failure) { error = String(failure) }
    finally { busy = false }
  }

  function back() {
    markdown = editor?.readMarkdown() ?? markdown
    if (dirty) backRequested = true
    else close()
  }
</script>

<section class="skills-panel" hidden={!active} aria-label="Навыки">
  {#if draft}
    <div class="skills-actions">
      <button type="button" class="button" onclick={back} disabled={busy}><Icon name="back" size={16} /> Назад к списку</button>
      <button type="button" class="button primary" onclick={() => save(false)} disabled={busy || !dirty}>Сохранить</button>
    </div>
    {#if backRequested}
      <div class="skills-actions" role="group" aria-label="Несохранённые изменения">
        <button type="button" class="button primary" onclick={() => save(true)} disabled={busy}>Сохранить и выйти</button>
        <button type="button" class="button" onclick={close} disabled={busy}>Выйти без сохранения</button>
        <button type="button" class="button" onclick={() => backRequested = false} disabled={busy}>Продолжить редактирование</button>
      </div>
    {/if}
    <label>Имя <input bind:value={draft.name} maxlength="80" disabled={busy} /></label>
    <label>Когда применять <input bind:value={draft.description} maxlength="240" disabled={busy} /></label>
    <strong>Инструкции и примеры</strong>
    <div class="skills-editor" inert={busy}>
      {#key draft.id}
        <MarkdownEditor bind:this={editor} value={initialMarkdown} {fontSize} {onZoom} onChange={(value) => markdown = value} />
      {/key}
    </div>
  {:else}
    <div class="skills-actions">
      <button type="button" class="button primary" disabled={busy} onclick={() => open()}><Icon name="plus" size={16} /> Создать навык</button>
    </div>
    {#if !catalog.length && !busy && !error}<p class="status">Навыков пока нет.</p>{/if}
    <div class="skills-list">
      {#each catalog as skill (skill.id)}
        <button type="button" class="note-row skill-row" disabled={busy} onclick={() => open(skill)}>
          <strong>{skill.name}</strong><small>{skill.description}</small>
        </button>
      {/each}
    </div>
  {/if}
  {#if error}<p class="status error" role="status">{error}</p>{/if}
</section>

<style>
  .skills-panel { min-width: 0; min-height: 0; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
  .skills-panel[hidden] { display: none; }
  .skills-actions { display: flex; flex-wrap: wrap; gap: 8px; }
  .skills-panel label { display: grid; gap: 4px; }
  .skills-panel input { min-width: 0; min-height: 30px; padding: 4px 8px; border: 1px solid var(--field-border); border-radius: 4px; background: var(--raised); color: inherit; }
  .skills-editor { min-height: 0; flex: 1; display: flex; flex-direction: column; overflow: hidden; }
  .skills-list { display: grid; align-content: start; gap: 5px; overflow: auto; }
  .skill-row { display: grid; gap: 3px; padding: 8px; text-align: start; justify-items: start; overflow-wrap: anywhere; background: var(--surface); border: 1px solid var(--border); border-radius: 4px; cursor: pointer; }
  .skill-row:hover { background: var(--hover); }
  .skill-row small { color: var(--muted); }
</style>
