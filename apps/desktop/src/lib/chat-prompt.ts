import { invoke } from '@tauri-apps/api/core'

export const defaultSystemPrompt = 'Отвечай на языке пользователя, коротко и по делу. Начинай с главного и ограничивайся тем, о чём спросили. Если запрос можно понять по-разному и это меняет ответ, задай один уточняющий вопрос. Если не знаешь ответа, скажи об этом прямо. Подробности и примеры добавляй по запросу.'

export async function loadSystemPrompt(): Promise<string> {
  const saved = await invoke<unknown>('load_app_data', { kind: 'systemPrompt' })
  if (saved === null) return defaultSystemPrompt
  if (typeof saved !== 'string') throw new Error('В файле системного промпта ожидается текст.')
  return saved
}

export function saveSystemPrompt(prompt: string) {
  return invoke<void>('save_app_data', { kind: 'systemPrompt', data: prompt === defaultSystemPrompt ? null : prompt })
}
