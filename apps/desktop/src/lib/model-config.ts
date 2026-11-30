export type Provider = 'ollama' | 'llamaCpp' | 'openAi'

export const providers = {
  ollama: { label: 'Ollama', defaultUrl: 'http://127.0.0.1:11434' },
  llamaCpp: { label: 'llama.cpp', defaultUrl: 'http://127.0.0.1:8080/v1' },
  openAi: { label: 'OpenAI-совместимый API', defaultUrl: 'http://127.0.0.1:1234/v1' },
} satisfies Record<Provider, { label: string; defaultUrl: string }>

export type ModelConnection = { provider: Provider; server: string; apiKey?: string }
export type ModelProfile = { id: string; provider: Provider; server: string; model: string; needsKey: boolean }
export type ModelConfig = { profiles: ModelProfile[]; selectedId: string }
export type ModelSelection = { id: string; connection: ModelConnection; model: string }

const configKey = 'my-simple-ai-model-profiles'

function isProvider(value: unknown): value is Provider {
  return value === 'ollama' || value === 'llamaCpp' || value === 'openAi'
}

export function readModelConfig(): ModelConfig {
  try {
    const stored = JSON.parse(localStorage.getItem(configKey) ?? 'null')
    if (Array.isArray(stored?.profiles) && typeof stored.selectedId === 'string') {
      const profiles = stored.profiles.filter((profile: ModelProfile) =>
        profile && typeof profile.id === 'string' && isProvider(profile.provider)
        && typeof profile.server === 'string' && typeof profile.model === 'string'
        && typeof profile.needsKey === 'boolean')
      return { profiles, selectedId: stored.selectedId }
    }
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

export function writeModelConfig(config: ModelConfig) {
  try {
    localStorage.setItem(configKey, JSON.stringify(config))
  } catch {
    // The profiles remain available for this session.
  }
}

export function selectModel(config: ModelConfig, keys: Record<string, string>): ModelSelection | null {
  const profile = config.profiles.find(item => item.id === config.selectedId)
  if (!profile?.model || (profile.needsKey && !keys[profile.id])) return null
  return {
    id: profile.id,
    connection: { provider: profile.provider, server: profile.server, apiKey: keys[profile.id] },
    model: profile.model,
  }
}
