import { restoreImages, type ChatImage } from './chat-images'
import type { Trace } from './chat-task'

export type ChatMessage = { role: 'user' | 'assistant'; content: string; local?: true; modelScope?: string; interrupted?: true; images?: ChatImage[]; trace?: Trace[] }
export type Conversation = { id: string; messages: ChatMessage[]; draft: string; draftImages?: ChatImage[] }
export type ChatGroup = { selectedId: string; chats: Conversation[] }
const storageKey = 'my-simple-ai-conversations-v1'

export function newConversation(): Conversation {
  return { id: crypto.randomUUID(), messages: [], draft: '' }
}

function isMessage(value: unknown): value is ChatMessage {
  if (!value || typeof value !== 'object') return false
  const message = value as Partial<ChatMessage>
  return (message.role === 'user' || message.role === 'assistant') && typeof message.content === 'string'
}

export function loadChatHistory(): ChatGroup | undefined {
  try {
    return parseChatHistory(JSON.parse(localStorage.getItem(storageKey) ?? '{}'))
  } catch {
    return undefined
  }
}

export function parseChatHistory(data: unknown): ChatGroup | undefined {
  try {
    if (!data || typeof data !== 'object') return undefined
    const stored = data as Record<string, unknown>
    const groups = Object.entries(stored).flatMap(([key, value]) => {
      const group = value as Partial<ChatGroup> | null
      if (!Array.isArray(group?.chats)) return []
      const chats = group.chats.filter(chat => chat && typeof chat.id === 'string'
        && typeof chat.draft === 'string' && Array.isArray(chat.messages)).map(chat => ({
        id: chat.id, draft: chat.draft, draftImages: restoreImages(chat.draftImages),
        messages: chat.messages.filter(isMessage).map(message => ({
          ...message, images: message.role === 'user' ? restoreImages(message.images) : undefined,
          trace: Array.isArray(message.trace) ? message.trace.filter(step => step && typeof step.label === 'string' && typeof step.result === 'string').slice(0, 40) : undefined,
          modelScope: key === 'all' || message.local ? message.modelScope : key,
        })),
      }))
      const selectedId = chats.find(chat => chat.id === group.selectedId)?.id ?? chats[0]?.id ?? ''
      return [{ key, selectedId, chats }]
    })
    if (!groups.length) return undefined
    const chats = [...new Map(groups.flatMap(group => group.chats).map(chat => [chat.id, chat])).values()]
    const selectedId = groups.find(group => group.key === 'all')?.selectedId
      ?? groups.find(group => group.chats.some(chat => chat.id === group.selectedId
      && (chat.messages.length || chat.draft)))?.selectedId ?? chats[0]?.id ?? ''
    return { selectedId, chats }
  } catch {
    return undefined
  }
}

export function saveChatHistory(history: ChatGroup | undefined): boolean {
  if (!history) return true
  try {
    localStorage.setItem(storageKey, JSON.stringify({ all: history }))
    return true
  } catch {
    // Keep names and original-file references even if thumbnails exceed the WebView quota.
    try {
      localStorage.setItem(storageKey, JSON.stringify({ all: history }, (key, value) => key === 'preview' ? undefined : value))
      return true
    } catch { return false }
  }
}

export function conversationTitle(chat: Conversation, index: number): string {
  const message = chat.messages.find(message => message.role === 'user')
  const first = message ? message.content || message.images?.[0]?.name || '' : chat.draft || chat.draftImages?.[0]?.name || ''
  return first.replace(/\s+/gu, ' ').trim().slice(0, 54) || `Чат ${index + 1}`
}
