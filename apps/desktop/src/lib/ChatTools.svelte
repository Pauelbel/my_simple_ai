<script lang="ts">
  import { tick } from 'svelte'
  import Icon from './Icon.svelte'
  import { shortModelName } from './model-label'
  import { chatTemperatures, providers, type ChatTemperature, type ModelConfig, type ModelSelection } from './model-config'

  let { config, selection, liveModels, temperature = $bindable(), changing = $bindable(false), onSave }: {
    config: ModelConfig; selection: ModelSelection | null; liveModels: string[] | null
    temperature: ChatTemperature; changing: boolean; onSave: (config: ModelConfig) => Promise<void>
  } = $props()
  let error = $state('')
  let groups = $derived(config.profiles.map(profile => {
    const names = (profile.id === selection?.id ? liveModels : null) ?? profile.models ?? [profile.model]
    return { profile, names }
  }))
  let unavailable = $derived(Boolean(selection && liveModels && !liveModels.includes(selection.model)))
  let temperatureLabel = $derived(chatTemperatures.find(option => option.value === temperature)?.label)
  const menuId = $props.id()
  const pickers = ['model', 'temperature'] as const
  type Picker = (typeof pickers)[number]
  let open = $state<Picker | null>(null)
  let trigger: HTMLButtonElement
  let menu = $state<HTMLDivElement>()

  async function showMenu(picker: Picker, button: HTMLButtonElement) {
    trigger = button
    open = picker
    await tick()
    if (open !== picker || !menu) return
    const current = menu.querySelector<HTMLButtonElement>('button:is([aria-current="true"], [aria-pressed="true"]):enabled')
    const initialFocus = current ?? menu.querySelector<HTMLButtonElement>('button:enabled') ?? menu
    initialFocus.focus()
  }

  function closeMenu(restoreFocus = false) {
    open = null
    if (restoreFocus) trigger.focus()
  }

  function outside(event: Event) {
    if (open && !event.composedPath().includes(trigger.parentElement!)) closeMenu()
  }

  function menuKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      closeMenu(true)
      return
    }
    if (!menu || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
    event.preventDefault()
    const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>('button:enabled'))
    if (!buttons.length) return
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1
      : (index + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
    buttons[next].focus()
  }

  async function choose(id: string, model: string) {
    const group = groups.find(item => item.profile.id === id)
    if (changing || !group?.names.includes(model)) return
    closeMenu(true)
    if (id === selection?.id && model === selection.model) return
    changing = true
    error = ''
    try {
      await onSave({ selectedId: id, profiles: config.profiles.map(profile => profile.id === id
        ? { ...profile, model, models: group.names } : profile) })
    } catch {
      error = 'Не удалось сохранить выбор модели.'
    } finally { changing = false }
  }
</script>

<svelte:window onpointerdown={outside} onfocusin={outside} onblur={() => closeMenu()} />
<div class="chat-tools">
  {#each pickers as picker}
    {@const isModel = picker === 'model'}
    {@const label = isModel ? 'Модель' : 'Температура генерации'}
    {@const value = isModel
      ? (selection ? shortModelName(selection.model) : config.profiles.length ? 'Выберите модель' : 'Нет подключений') + (unavailable ? ' · недоступна' : '')
      : temperatureLabel}
    <div class="picker" class:temperature-picker={!isModel}>
      <button class="picker-trigger" type="button" aria-label={label + ' · ' + value}
        aria-haspopup="dialog" aria-expanded={open === picker} aria-controls={open === picker ? menuId : undefined}
        title={label + ' · ' + (isModel && selection ? selection.model : value)} disabled={isModel && changing}
        onclick={event => open === picker ? closeMenu() : showMenu(picker, event.currentTarget)}
        onkeydown={event => { if (event.key === 'ArrowDown') { event.preventDefault(); void showMenu(picker, event.currentTarget) } }}>
        <span>{value}</span>
        <Icon name="chevron" size={12} />
      </button>
      {#if open === picker}
        <div class="picker-menu" role="dialog" aria-label={label} id={menuId}
          tabindex="-1" bind:this={menu} onkeydown={menuKey}>
          {#if isModel}
            {#if !groups.length}<div class="group-label">Нет подключений к моделям</div>{/if}
            {#each groups as { profile, names } (profile.id)}
              <div role="group" aria-label={providers[profile.provider].label + ' · ' + profile.server}>
                <div class="group-label">{providers[profile.provider].label} · {profile.server}</div>
                {#if !names.length}<div class="group-label">Нет доступных моделей</div>{/if}
                {#each names as name}
                  <button type="button" class="option" aria-current={profile.id === selection?.id && name === selection.model ? 'true' : undefined}
                    disabled={profile.needsKey && !profile.protectedKey}
                    title={name} onclick={() => void choose(profile.id, name)}>{shortModelName(name)}</button>
                {/each}
              </div>
            {/each}
          {:else}
            {#each chatTemperatures as option (option.value)}
              <button type="button" class="option" aria-pressed={temperature === option.value}
                onclick={() => { temperature = option.value; closeMenu(true) }}>{option.label}</button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  {/each}
  {#if error}<small role="alert">{error}</small>{/if}
</div>

<style>
  .chat-tools { position: relative; min-width: 0; display: flex; align-items: center; gap: 2px; }
  .picker { position: relative; min-width: 24px; }
  .temperature-picker { flex: none; }
  .temperature-picker .picker-menu { left: auto; right: 0; }
  .picker-trigger { display: flex; align-items: center; gap: 6px; min-width: 0; max-width: min(100%, 28ch); height: 28px; padding: 0 6px; font: inherit; font-size: 12px; color: var(--text); background: transparent; border: 0; border-radius: 5px; cursor: pointer; }
  .picker-trigger:hover:enabled { background: var(--hover); }
  .picker-trigger span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .picker-trigger :global(svg) { flex: none; transform: rotate(90deg); }
  .picker-menu { position: absolute; z-index: 4; left: 0; bottom: calc(100% + 5px); width: max-content; max-width: min(340px, calc(100cqi - 32px)); max-height: min(42vh, 300px); overflow: auto; padding: 4px; background: var(--surface); color: var(--text); border: 1px solid var(--border); border-radius: 8px; box-shadow: var(--popover-shadow); }
  .group-label { padding: 4px 6px; font-size: 11px; color: var(--muted); overflow-wrap: anywhere; }
  .option { display: block; width: 100%; padding: 5px 7px; border: 0; border-radius: 4px; font: inherit; font-size: 12px; text-align: left; overflow-wrap: anywhere; background: transparent; cursor: pointer; }
  .option[aria-current], .option[aria-pressed="true"] { background: var(--selected); }
  .option:hover:enabled, .option:focus-visible { background: var(--hover); }
  small { position: absolute; bottom: calc(100% + 4px); z-index: 3; width: max-content; max-width: min(200px, 100cqi); padding: 4px 6px; border-radius: 4px; background: var(--surface); color: var(--danger); }
</style>
