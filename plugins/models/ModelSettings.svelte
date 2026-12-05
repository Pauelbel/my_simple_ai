<script lang="ts">
  import { localEndpoint, modelPresets } from './provider.mjs'

  type Profile = { server: string; model: string }
  let { profile, onChange, discover, probe }: {
    profile: Profile
    onChange: (profile: Profile) => void
    discover: (server: string) => Promise<string[]>
    probe: (server: string, model: string) => Promise<string>
  } = $props()

  let models = $state<string[]>([])
  let phase = $state<'discovery' | 'reply'>()
  let message = $state('')
  let error = $state(false)

  function setServer(server: string) {
    onChange({ server, model: '' })
    models = []
    message = ''
    error = false
  }

  async function check(kind: 'discovery' | 'reply') {
    if (phase) return
    phase = kind
    message = ''
    error = false
    try {
      const endpoint = localEndpoint(profile.server)
      if (kind === 'discovery') {
        models = await discover(endpoint)
        const model = models.includes(profile.model) ? profile.model : (models[0] ?? '')
        onChange({ server: endpoint, model })
        message = models.length ? 'Модели найдены. Проверь ответ выбранной модели.' : 'Сервер доступен, но не вернул ни одной модели.'
      } else {
        const reply = await probe(endpoint, profile.model)
        message = 'Модель ответила: ' + reply
      }
    } catch (reason) {
      error = true
      message = reason instanceof Error ? reason.message : 'Не удалось проверить подключение.'
    } finally { phase = undefined }
  }
</script>

<section class="settings-card models-settings" aria-labelledby="model-connection-title">
  <h2 id="model-connection-title">Локальная модель</h2>
  <div class="presets" aria-label="Готовые примеры" aria-describedby="model-presets-help">
    <button type="button" class="button" aria-describedby="model-presets-help" disabled={!!phase} onclick={() => setServer(modelPresets.strata)}>Пример Strata</button>
    <button type="button" class="button" aria-describedby="model-presets-help" disabled={!!phase} onclick={() => setServer(modelPresets.ollama)}>Пример Ollama</button>
  </div>
  <p id="model-presets-help">Кнопки подставляют адрес по умолчанию. Проверь, что сервер запущен.</p>
  <label>
    Адрес сервера
    <input type="url" aria-describedby="model-address-help" placeholder="http://127.0.0.1:11434"
      value={profile.server} disabled={!!phase} oninput={(event) => setServer(event.currentTarget.value)} />
  </label>
  <p id="model-address-help">
    Можно с <code>/v1</code> или без него: мы добавим его сами.
    Например, Strata: <code>http://127.0.0.1:47831</code>, Ollama: <code>http://127.0.0.1:11434</code>.
    Если сервер запущен на другом порту, впиши этот порт после двоеточия.
    Без порта используется стандартный HTTP-порт 80.
  </p>
  <button type="button" class="button" disabled={!!phase || !profile.server.trim()} aria-describedby="model-discovery-help" onclick={() => check('discovery')}>
    {phase === 'discovery' ? 'Загружаю список…' : 'Найти модели'}
  </button>
  <p id="model-discovery-help">Показывает, какие модели видит сервер, но не проверяет их ответы.</p>
  {#if models.length || profile.model}
    <label>
      Модель
      <select aria-describedby="model-probe-help" value={profile.model} disabled={!!phase} onchange={(event) => {
        onChange({ ...profile, model: event.currentTarget.value })
        message = ''
      }}>
        {#if profile.model && !models.includes(profile.model)}<option value={profile.model}>{profile.model}</option>{/if}
        {#each models as name (name)}<option value={name}>{name}</option>{/each}
      </select>
    </label>
    <button type="button" class="button primary" disabled={!!phase || !profile.model} aria-describedby="model-probe-help" onclick={() => check('reply')}>
      {phase === 'reply' ? 'Жду ответ…' : 'Проверить ответ'}
    </button>
    <p id="model-probe-help">Короткий тестовый запрос к выбранной модели. История чата и заметки не отправляются.</p>
  {/if}
  {#if message}<p role={error ? 'alert' : 'status'} class:error>{message}</p>{/if}
</section>

<style>
  .models-settings { display: grid; gap: 8px; }
  h2, p { margin: 0; }
  h2 { font-size: 15px; }
  p { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  .error { color: var(--danger); }
  .presets { display: flex; flex-wrap: wrap; gap: 6px; }
  label { display: grid; gap: 4px; }
  input, select {
    min-width: 0;
    height: var(--compact-control-height);
    padding: 0 6px;
    color: var(--text);
    background: var(--surface-2);
    border: 1px solid var(--field-border);
    border-radius: var(--control-radius);
    font: inherit;
  }
  .models-settings > .button { justify-self: start; }
</style>
