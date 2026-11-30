<script lang="ts">
  import Icon from './Icon.svelte'
  import { imageTypes } from './chat-images'
  import { providers, type ModelConfig, type ModelSelection } from './model-config'

  let { config, selection, liveModels, changing = $bindable(false), canAttach, onSave, onSettings, onFiles }: {
    config: ModelConfig; selection: ModelSelection | null; liveModels: string[] | null
    changing: boolean; canAttach: boolean; onSave: (config: ModelConfig) => Promise<void>
    onSettings: () => void; onFiles: (files: File[]) => void
  } = $props()
  let input: HTMLInputElement
  let error = $state('')
  let groups = $derived(config.profiles.map(profile => {
    const names = (profile.id === selection?.id ? liveModels : null) ?? profile.models ?? [profile.model]
    return { profile, names }
  }))
  let selected = $derived(selection ? JSON.stringify([selection.id, selection.model]) : '')

  async function choose(control: HTMLSelectElement) {
    const [id, model] = JSON.parse(control.value) as [string, string]
    const group = groups.find(item => item.profile.id === id)
    if (changing || !group?.names.includes(model)) return
    changing = true
    error = ''
    try {
      await onSave({ selectedId: id, profiles: config.profiles.map(profile => profile.id === id
        ? { ...profile, model, models: group.names } : profile) })
    } catch {
      control.value = selected
      error = 'Не удалось сохранить выбор модели.'
    } finally { changing = false }
  }
</script>

<div class="chat-tools">
  <div class="model-label">
    <label for="chat-model">Выбрать модель</label>
    <button class="settings" type="button" title="Настройки моделей" aria-label="Настройки моделей" onclick={onSettings}>
      <Icon name="settings" size={15} />
    </button>
  </div>
  <select id="chat-model" value={selected} title={selection?.model ?? 'Выбрать модель'}
    disabled={changing || !config.profiles.length} onchange={event => void choose(event.currentTarget)}>
    {#if !selection}<option value="" disabled>{config.profiles.length ? 'Выберите модель' : 'Нет подключений'}</option>{/if}
    {#each groups as group (group.profile.id)}
      <optgroup label={providers[group.profile.provider].label + ' · ' + group.profile.server}
        disabled={group.profile.needsKey && !group.profile.protectedKey}>
        {#if group.profile.id === selection?.id && !group.names.includes(selection.model)}
          <option value={selected} disabled>{selection.model} · недоступна</option>
        {/if}
        {#each group.names as name}
          <option value={JSON.stringify([group.profile.id, name])}>{name}</option>
        {/each}
      </optgroup>
    {/each}
  </select>
  {#if error}<small role="alert">{error}</small>{/if}
  <input type="file" multiple accept={imageTypes} bind:this={input} hidden onchange={() => {
    onFiles(Array.from(input.files ?? []))
    input.value = ''
  }} />
  <button class="button attach" type="button" disabled={!canAttach} title="Прикрепить PNG, JPEG или WebP. Для вставки из буфера нажмите Ctrl+V в поле сообщения"
    onclick={() => input.click()}><Icon name="paperclip" size={15} />Добавить файлы</button>
</div>

<style>
  .chat-tools { min-width: 0; display: grid; gap: 5px; padding: 5px 8px 8px; border-bottom: 1px solid var(--border); }
  .model-label { display: flex; align-items: center; justify-content: space-between; gap: 3px; color: var(--muted); font-size: 12px; }
  .settings { display: grid; place-items: center; padding: 3px; border: none; border-radius: 4px; background: transparent; color: var(--muted); cursor: pointer; }
  .settings:hover { background: var(--hover); color: var(--text); }
  select { width: 100%; min-width: 0; padding: 4px; font: inherit; font-size: 12px; text-overflow: ellipsis; color: var(--text); background: var(--raised); border: 1px solid var(--field-border); border-radius: 5px; }
  .attach { display: flex; align-items: center; justify-content: flex-start; gap: 5px; padding: 4px 5px; font-size: 12px; line-height: 1.2; }
  .attach :global(svg) { flex: none; }
  small { color: var(--danger); }
</style>
