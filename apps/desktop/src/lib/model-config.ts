export type Provider = 'ollama' | 'llamaCpp' | 'openAi'

export const providers = {
  ollama: { label: 'Ollama', defaultUrl: 'http://127.0.0.1:11434' },
  llamaCpp: { label: 'llama.cpp', defaultUrl: 'http://127.0.0.1:8080/v1' },
  openAi: { label: 'OpenAI-совместимый API', defaultUrl: 'http://127.0.0.1:1234/v1' },
} satisfies Record<Provider, { label: string; defaultUrl: string }>

export type ModelConnection = { provider: Provider; server: string; apiKey?: string; profileId?: string; protectedKey?: string }
export type ModelProfile = { id: string; provider: Provider; server: string; model: string; models?: string[]; needsKey: boolean; protectedKey?: string }
export type ModelConfig = { profiles: ModelProfile[]; selectedId: string }
export type ModelSelection = { id: string; connection: ModelConnection; model: string }

export const chatTemperatures = [
  { value: 0, label: 'Отключить' },
  { value: 0.2, label: 'Лёгкая' },
  { value: 0.8, label: 'Средняя' },
  { value: 1.2, label: 'Высокая' },
] as const
export type ChatTemperature = (typeof chatTemperatures)[number]['value']

const configKey = 'my-simple-ai-model-profiles'

function isProvider(value: unknown): value is Provider {
  return value === 'ollama' || value === 'llamaCpp' || value === 'openAi'
}

export function readModelConfig(): ModelConfig {
  try {
    const saved = parseModelConfig(JSON.parse(localStorage.getItem(configKey) ?? 'null'))
    if (saved) return saved
    const legacy = JSON.parse(localStorage.getItem('my-simple-ai-model-connection')
      ?? localStorage.getItem('my-simple-ai-ollama-connection') ?? 'null')
    if (typeof legacy?.server === 'string' && typeof legacy?.model === 'string' && legacy.model) {
      const profile: ModelProfile = {
        id: 'previous', provider: isProvider(legacy.provider) ? legacy.provider : 'ollama',
        server: legacy.server, model: legacy.model, needsKey: false,
      }
      return { profiles: [profile], selectedId: profile.id }
    }
  } catch {
    // Settings can still be entered when local preferences are unavailable.
  }
  return { profiles: [], selectedId: '' }
}

export function parseModelConfig(data: unknown): ModelConfig | undefined {
  const stored = data as Partial<ModelConfig> | null
  if (!Array.isArray(stored?.profiles) || typeof stored.selectedId !== 'string') return undefined
  const profiles = stored.profiles.filter(profile =>
    profile && typeof profile.id === 'string' && isProvider(profile.provider)
    && typeof profile.server === 'string' && typeof profile.model === 'string'
    && typeof profile.needsKey === 'boolean').map(({ id, provider, server, model, models, needsKey, protectedKey }) =>
      ({ id, provider, server, model, models: Array.isArray(models) ? models.filter(name => typeof name === 'string' && name.trim()) : undefined,
        needsKey, protectedKey: typeof protectedKey === 'string' ? protectedKey : undefined }))
  return { profiles, selectedId: stored.selectedId }
}

export function writeModelConfig(config: ModelConfig) {
  try {
    // The WebView fallback only keeps public connection settings.
    const profiles = config.profiles.map(({ id, provider, server, model, models, needsKey }) => ({ id, provider, server, model, models, needsKey }))
    localStorage.setItem(configKey, JSON.stringify({ profiles, selectedId: config.selectedId }))
  } catch {
    // The profiles remain available for this session.
  }
}

export function selectModel(config: ModelConfig): ModelSelection | null {
  const profile = config.profiles.find(item => item.id === config.selectedId)
  if (!profile?.model || (profile.needsKey && !profile.protectedKey)) return null
  return {
    id: profile.id,
    connection: { provider: profile.provider, server: profile.server, profileId: profile.id, protectedKey: profile.protectedKey },
    model: profile.model,
  }
}
