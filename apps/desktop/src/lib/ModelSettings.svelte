<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { untrack } from 'svelte'
  import { shortModelName, shortServerName } from './model-label'
  import { providers, type ModelConfig, type ModelConnection, type ModelProfile, type Provider } from './model-config'

  let { config, onSave, busy = $bindable(false), disabled }: {
    config: ModelConfig
    onSave: (next: ModelConfig) => Promise<void>
    busy: boolean
    disabled: boolean
  } = $props()

  function splitAddress(server: string) {
    try {
      const url = new URL(server)
      const port = url.port
      url.port = ''
      return { address: url.href.replace(/\/+$/, ''), port }
    } catch {
      return { address: server, port: '' }
    }
  }

  const initial = untrack(() => config.profiles.find(profile => profile.id === config.selectedId))
  const initialProvider = initial?.provider ?? 'llamaCpp'
  const initialAddress = splitAddress(initial?.server ?? providers[initialProvider].defaultUrl)
  let profileId = $state(initial?.id ?? '')
  const editedProfile = $derived(config.profiles.find(item => item.id === profileId))
  let provider = $state<Provider>(initialProvider)
  let address = $state(initialAddress.address)
  let port = $state(initialAddress.port)
  let portEdited = false
  let apiKey = $state('')
  let model = $state(initial?.model ?? '')
  let verification = $state<{ connection: ModelConnection; models: string[] } | null>(null)
  let checking = $state(false)
  let status = $state('')
  let failed = $state(false)
  let locked = $derived(disabled || checking || busy)
  let editing = $derived(config.profiles.find(profile => profile.id === profileId))
  let savedKey = $derived.by(() => {
    try {
      return editing?.provider === provider && editing.server === serverAddress() ? editing.protectedKey : undefined
    } catch {
      return undefined
    }
  })

  function resetStatus() {
    verification = null
    status = ''
    failed = false
  }

  function editProfile(id: string) {
    const previous = config.profiles.find(profile => profile.id === id)
    profileId = previous?.id ?? ''
    provider = previous?.provider ?? 'llamaCpp'
    setAddress(previous?.server ?? providers[provider].defaultUrl)
    apiKey = ''
    model = previous?.model ?? ''
    resetStatus()
  }

  function changeProvider(next: Provider) {
    provider = next
    setAddress(providers[next].defaultUrl)
    apiKey = ''
    model = ''
    resetStatus()
  }

  function setAddress(server: string) {
    const endpoint = splitAddress(server)
    address = endpoint.address
    port = endpoint.port
    portEdited = false
  }

  function changeAddress() {
    if (!portEdited) port = ''
    resetStatus()
  }

  function serverAddress(): string {
    const input = address.trim()
    const url = new URL(input)
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password || url.search || url.hash) {
      throw new Error('Введите HTTP или HTTPS адрес без логина, пароля и параметров.')
    }
    const customPort = port.trim()
    // URL.port is empty for an explicitly specified default port (80 or 443).
    const hasAddressPort = url.port !== '' || /^https?:\/\/(?:\[[^\]]+\]|[^:/?#]+):\d+(?=[/?#]|$)/i.test(input)
    if (customPort && !hasAddressPort) {
      if (!/^\d+$/.test(customPort) || Number(customPort) < 1 || Number(customPort) > 65535) {
        throw new Error('Введите порт от 1 до 65535.')
      }
      url.port = customPort
    }
    if (provider === 'openAi') {
      const path = url.pathname.replace(/\/+$/, '')
      if (path.endsWith('/v1/chat/completions')) {
        url.pathname = path.slice(0, -'/chat/completions'.length)
      }
    }
    return url.href.replace(/\/+$/, '')
  }

  function makeConnection(): ModelConnection {
    const server = serverAddress()
    if (apiKey.trim()) return { provider, server, apiKey: apiKey.trim() }
    return { provider, server, profileId: profileId, protectedKey: savedKey }
  }

  async function checkConnection(event: SubmitEvent) {
    event.preventDefault()
    if (locked) return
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

  async function saveProfile() {
    if (!verification?.models.includes(model) || locked) return
    const { connection, models } = verification
    const id = profileId || crypto.randomUUID()
    busy = true
    try {
      const protectedKey = connection.apiKey
        ? await invoke<string>('protect_model_key', { connection: { ...connection, profileId: id } })
        : connection.protectedKey
      const profile: ModelProfile = {
        id, provider: connection.provider, server: connection.server, model, models, needsKey: Boolean(protectedKey), protectedKey,
      }
      await onSave({ profiles: [...config.profiles.filter(item => item.id !== id), profile], selectedId: id })
      profileId = id
      apiKey = ''
      verification = null
      failed = false
      status = 'Модель выбрана для чата.'
    } catch (error) {
      failed = true
      status = 'Не удалось сохранить подключение. ' + String(error)
    } finally {
      busy = false
    }
  }

  async function forgetKey() {
    if (locked || !savedKey) return
    busy = true
    try {
      const profiles = config.profiles.map(profile => profile.id === profileId
        ? { ...profile, needsKey: false, protectedKey: undefined } : profile)
      await onSave({ ...config, profiles })
      apiKey = ''
      resetStatus()
      status = 'Сохранённый ключ удалён.'
    } catch (error) {
      failed = true
      status = 'Не удалось удалить ключ. ' + String(error)
    } finally {
      busy = false
    }
  }

  async function useSaved() {
    if (!canUseSaved()) return
    busy = true
    try {
      await onSave({ ...config, selectedId: profileId })
      status = 'Сохранённая модель выбрана для чата.'
      failed = false
    } catch (error) {
      failed = true
      status = 'Не удалось выбрать модель. ' + String(error)
    } finally {
      busy = false
    }
  }

  function canUseSaved() {
    if (!editing || locked || editing.id === config.selectedId || apiKey.trim()) return false
    if (editing.needsKey && !savedKey) return false
    try {
      return provider === editing.provider && serverAddress() === editing.server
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
      <select id="model-profile" value={profileId} title={editedProfile ? `${editedProfile.model} · ${editedProfile.server}` : undefined}
        onchange={(event) => editProfile(event.currentTarget.value)} disabled={locked}>
        <option value="">Новое подключение</option>
        {#each config.profiles as profile (profile.id)}
          <option value={profile.id} title={`${profile.model} · ${profile.server}`}>{shortModelName(profile.model)} · {shortServerName(profile.server)}</option>
        {/each}
      </select>
      {#if profileId}<button class="button" onclick={() => editProfile('')} disabled={locked}>Добавить</button>{/if}
    </div>
    <form onsubmit={checkConnection}>
      <label for="model-provider">Тип сервера</label>
      <select id="model-provider" value={provider} onchange={(event) => changeProvider(event.currentTarget.value as Provider)}
        disabled={locked}>
        {#each Object.entries(providers) as [id, option] (id)}
          <option value={id}>{option.label}</option>
        {/each}
      </select>
      <div class="server-row">
        <div><label for="model-server">Адрес сервера</label>
          <input id="model-server" type="url" bind:value={address} oninput={changeAddress} disabled={locked}
            aria-describedby="model-address-hint" autocomplete="off" spellcheck="false" required /></div>
        <div><label for="model-port">Порт</label>
          <input id="model-port" inputmode="numeric" bind:value={port} oninput={() => { portEdited = true; resetStatus() }} disabled={locked}
            aria-describedby="model-address-hint" autocomplete="off" maxlength="5" /></div>
      </div>
      <p id="model-address-hint">
        {#if provider === 'openAi'}Можно вставить URL из VS Code: базовый адрес или полный адрес с /v1/chat/completions.
          ID модели выбирается после проверки. {/if}Отдельный порт необязателен. Если он уже указан в адресе, дублировать его не нужно.
      </p>
      <label for="model-token">Ключ API (если нужен)</label>
      <input id="model-token" type="password" bind:value={apiKey} oninput={resetStatus} disabled={locked}
        placeholder={savedKey ? 'Ключ сохранён. Введите новый для замены' : undefined}
        aria-describedby="model-key-hint" autocomplete="off" spellcheck="false" />
      <p id="model-key-hint">{editing?.needsKey && !editing.protectedKey ? 'Введите прежний ключ ещё раз, чтобы сохранить его. ' : ''}Windows шифрует ключ для вашей учётной записи при сохранении модели.</p>
      {#if savedKey}
        <div class="actions"><button class="button" type="button" onclick={forgetKey} disabled={locked}>Удалить сохранённый ключ</button></div>
      {/if}
      <div class="actions">
        <button class="button primary" type="submit" disabled={locked}>
          {checking ? 'Проверяю…' : 'Проверить подключение'}
        </button>
        {#if canUseSaved()}
          <button class="button" type="button" onclick={useSaved}>Использовать сохранённую модель</button>
        {/if}
      </div>
    </form>
    {#if verification?.models.length}
      <label for="verified-model">Модель</label>
      <select id="verified-model" bind:value={model} title={model || undefined} disabled={locked}>
        {#each verification.models as name (name)}<option value={name} title={name}>{shortModelName(name)}</option>{/each}
      </select>
      <div class="actions"><button class="button primary" onclick={saveProfile} disabled={!model || locked}>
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
