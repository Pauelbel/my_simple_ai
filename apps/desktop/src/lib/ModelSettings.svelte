<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { untrack } from 'svelte'
  import { providers, type ModelConfig, type ModelConnection, type ModelProfile, type Provider } from './model-config'

  let { config = $bindable(), sessionKeys = $bindable(), disabled }: {
    config: ModelConfig
    sessionKeys: Record<string, string>
    disabled: boolean
  } = $props()

  function split(url: string) {
    try {
      const parsed = new URL(url)
      const port = parsed.port
      parsed.port = ''
      return { address: parsed.href.replace(/\/+$/, ''), port }
    } catch {
      return { address: url, port: '' }
    }
  }

  const initial = untrack(() => config.profiles.find(profile => profile.id === config.selectedId))
  const initialProvider = initial?.provider ?? 'llamaCpp'
  const initialAddress = split(initial?.server ?? providers[initialProvider].defaultUrl)
  let profileId = $state(initial?.id ?? '')
  let provider = $state<Provider>(initialProvider)
  let address = $state(initialAddress.address)
  let port = $state(initialAddress.port)
  let apiKey = $state(untrack(() => initial ? sessionKeys[initial.id] ?? '' : ''))
  let model = $state(initial?.model ?? '')
  let verification = $state<{ connection: ModelConnection; models: string[] } | null>(null)
  let checking = $state(false)
  let status = $state('')
  let failed = $state(false)

  function resetStatus() {
    verification = null
    status = ''
    failed = false
  }

  function editProfile(id: string) {
    const previous = config.profiles.find(profile => profile.id === id)
    profileId = previous?.id ?? ''
    provider = previous?.provider ?? 'llamaCpp'
    const endpoint = split(previous?.server ?? providers[provider].defaultUrl)
    address = endpoint.address
    port = endpoint.port
    apiKey = previous ? sessionKeys[previous.id] ?? '' : ''
    model = previous?.model ?? ''
    resetStatus()
  }

  function changeProvider(next: Provider) {
    provider = next
    const endpoint = split(providers[next].defaultUrl)
    address = endpoint.address
    port = endpoint.port
    apiKey = ''
    model = ''
    resetStatus()
  }

  function makeConnection(): ModelConnection {
    const url = new URL(address.trim())
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) {
      throw new Error('Введите HTTP или HTTPS адрес без логина, пароля и параметров.')
    }
    const customPort = port.trim()
    if (customPort && !url.port) {
      if (!/^\d+$/.test(customPort) || Number(customPort) < 1 || Number(customPort) > 65535) {
        throw new Error('Введите порт от 1 до 65535.')
      }
      url.port = customPort
    }
    return { provider, server: url.href.replace(/\/+$/, ''), apiKey: apiKey.trim() || undefined }
  }

  async function checkConnection(event: SubmitEvent) {
    event.preventDefault()
    if (checking || disabled) return
    resetStatus()
    checking = true
    try {
      let connection: ModelConnection
      try {
        connection = makeConnection()
      } catch (error) {
        throw new Error(error instanceof Error && error.message !== 'Invalid URL'
          ? error.message : 'Введите адрес сервера, например http://127.0.0.1.')
      }
      const models = await invoke<string[]>('model_list', { connection })
      const endpoint = split(connection.server)
      address = endpoint.address
      port = endpoint.port
      verification = { connection, models }
      if (!models.includes(model)) model = models[0] ?? ''
      status = models.length ? 'Подключение работает. Выберите модель и сохраните подключение.'
        : 'Сервер отвечает, но не сообщил о доступных моделях.'
    } catch (error) {
      failed = true
      status = error instanceof Error ? error.message : String(error)
    } finally {
      checking = false
    }
  }

  function saveProfile() {
    if (!verification?.models.includes(model) || checking || disabled) return
    const { connection } = verification
    const id = profileId || crypto.randomUUID()
    const profile: ModelProfile = {
      id, provider: connection.provider, server: connection.server, model, needsKey: Boolean(connection.apiKey),
    }
    if (connection.apiKey) sessionKeys = { ...sessionKeys, [id]: connection.apiKey }
    else if (sessionKeys[id]) {
      const next = { ...sessionKeys }
      delete next[id]
      sessionKeys = next
    }
    config = { profiles: [...config.profiles.filter(item => item.id !== id), profile], selectedId: id }
    profileId = id
    status = 'Модель выбрана для чата.'
  }

  function useSaved() {
    if (canUseSaved() && profileId) {
      config = { ...config, selectedId: profileId }
      status = 'Сохранённая модель выбрана для чата.'
      failed = false
    }
  }

  function canUseSaved() {
    const previous = config.profiles.find(profile => profile.id === profileId)
    if (!previous || disabled || checking || previous.id === config.selectedId) return false
    if (previous.needsKey && !sessionKeys[previous.id]) return false
    try {
      const current = makeConnection()
      return current.provider === previous.provider && current.server === previous.server
        && (current.apiKey ?? '') === (sessionKeys[previous.id] ?? '')
    } catch {
      return false
    }
  }
</script>

<div class="model-settings">
  <section class="model-card" aria-labelledby="models-title">
    <h2 id="models-title">Модели</h2>
    <div class="profiles">
      <label for="model-profile">Подключение</label>
      <select id="model-profile" value={profileId} onchange={(event) => editProfile(event.currentTarget.value)} disabled={checking || disabled}>
        <option value="">Новое подключение</option>
        {#each config.profiles as profile (profile.id)}
          <option value={profile.id}>{providers[profile.provider].label} · {profile.model} · {profile.server}</option>
        {/each}
      </select>
      {#if profileId}<button class="button" onclick={() => editProfile('')} disabled={checking || disabled}>Добавить</button>{/if}
    </div>
    <form onsubmit={checkConnection}>
      <label for="model-provider">Тип сервера</label>
      <select id="model-provider" value={provider} onchange={(event) => changeProvider(event.currentTarget.value as Provider)}
        disabled={checking || disabled}>
        {#each Object.entries(providers) as [id, option] (id)}
          <option value={id}>{option.label}</option>
        {/each}
      </select>
      <div class="server-row">
        <div><label for="model-server">Адрес сервера</label>
          <input id="model-server" type="url" bind:value={address} oninput={resetStatus} disabled={checking || disabled}
            autocomplete="off" spellcheck="false" required /></div>
        <div><label for="model-port">Порт</label>
          <input id="model-port" inputmode="numeric" bind:value={port} oninput={resetStatus} disabled={checking || disabled}
            autocomplete="off" maxlength="5" /></div>
      </div>
      <label for="model-token">Ключ API (если нужен)</label>
      <input id="model-token" type="password" bind:value={apiKey} oninput={resetStatus} disabled={checking || disabled} autocomplete="off" />
      <p>Ключ хранится только до закрытия приложения.</p>
      <div class="actions">
        <button class="button primary" type="submit" disabled={checking || disabled}>
          {checking ? 'Проверяю…' : 'Проверить подключение'}
        </button>
        {#if canUseSaved()}
          <button class="button" type="button" onclick={useSaved}>Использовать сохранённую модель</button>
        {/if}
      </div>
    </form>
    {#if verification?.models.length}
      <label for="verified-model">Модель</label>
      <select id="verified-model" bind:value={model} disabled={checking || disabled}>
        {#each verification.models as name (name)}<option value={name}>{name}</option>{/each}
      </select>
      <div class="actions"><button class="button primary" onclick={saveProfile} disabled={!model || disabled}>
        Сохранить и выбрать модель
      </button></div>
    {/if}
    {#if status}<p role="status" class:error={failed}>{status}</p>{/if}
  </section>
</div>

<style>
  .model-settings { min-height: 0; overflow: auto; padding: 20px 24px; }
  .model-card { width: min(100%, 680px); margin-inline: auto; display: grid; gap: 10px; border: 1px solid var(--border);
    border-radius: 8px; padding: 16px; background: var(--surface); }
  h2 { margin: 0 0 4px; font-size: 17px; }
  form, .server-row > div { display: grid; gap: 6px; min-width: 0; }
  .profiles, .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .profiles select { flex: 1; }
  .server-row { display: grid; grid-template-columns: minmax(0, 1fr) 84px; gap: 8px; }
  label, p { font-size: 13px; color: var(--muted); }
  p { margin: 0; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  select, input { min-width: 0; width: 100%; padding: 5px 7px; border: 1px solid var(--field-border);
    border-radius: 5px; background: var(--raised); color: var(--text); font: inherit; font-size: 13px; }
</style>
