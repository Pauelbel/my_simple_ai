<script lang="ts">
  import ModelSettings from '../../../plugins/models/ModelSettings.svelte'
  const key = 'my-simple-ai.models-preview.v1'
  let profile = $state({ server: '', model: '' })
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (typeof saved?.server === 'string' && typeof saved?.model === 'string') profile = saved
  } catch { /* Start with an empty profile if storage is unavailable. */ }

  function save(next: typeof profile) {
    profile = next
    try { localStorage.setItem(key, JSON.stringify(next)) } catch { /* Keep the current session usable. */ }
  }

  async function check<T>(action: 'list' | 'probe', server: string, model?: string): Promise<T> {
    const response = await fetch('/__msa-dev/models', {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-msa-dev': 'models' },
      body: JSON.stringify({ action, server, model }),
    })
    const payload = await response.json()
    if (!response.ok) throw new Error(payload.error ?? 'Не удалось завершить проверку.')
    return payload.data
  }
</script>

<div class="settings-content">
  <ModelSettings {profile} onChange={save}
    discover={(server) => check<string[]>('list', server)}
    probe={(server, model) => check<string>('probe', server, model)} />
</div>