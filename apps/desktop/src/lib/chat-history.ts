import { restoreImages, type ChatImage } from './chat-images'

export type ChatMessage = { role: 'user' | 'assistant'; content: string; local?: true; modelScope?: string; interrupted?: true; images?: ChatImage[] }
export type Conversation = { id: string; messages: ChatMessage[]; draft: string; pageTopic: boolean; draftImages?: ChatImage[] }
export type ChatGroup = { selectedId: string; chats: Conversation[] }
const storageKey = 'my-simple-ai-conversations-v1'

export function newConversation(): Conversation {
  return { id: crypto.randomUUID(), messages: [], draft: '', pageTopic: false }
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
        id: chat.id, draft: chat.draft, draftImages: restoreImages(chat.draftImages), pageTopic: chat.pageTopic === true,
        messages: chat.messages.filter(isMessage).map(message => ({
          ...message, images: message.role === 'user' ? restoreImages(message.images) : undefined,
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

export function asksAboutPage(prompt: string, previousTurnUsedPage: boolean): boolean {
  const words = prompt.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? []
  const pageWords = /^(?:страниц[а-яё]*|сайт[а-яё]*|вкладк[а-яё]*|браузер[а-яё]*|вебстраниц[а-яё]*|здесь|тут|здешн[а-яё]*)$/u
  if (words.some(word => pageWords.test(word))) return true
  const text = words.join(' ')
  if (/\b(?:on this page|on this site|in this tab|what is here)\b/u.test(text)) return true
  if (/(?:^| )(?:на экране|этой статьи|эту статью|этого текста|видимый текст|видимые кнопки|открытой статьи|перескажи статью|суммируй статью|о ч[её]м (?:эта )?статья)(?: |$)/u.test(text)) return true
  return previousTurnUsedPage
    && /^(?:а(?: |$)|и(?: |$)|ещ[её] |теперь |уточни(?: |$)|продолжи(?: |$)|подробнее(?: |$)|где |почему |кто |когда |что (?:дальше|там|ещ[её]|получилось|изменилось)|перескажи |сократи |выдели |and |what about |tell me more)/u.test(text)
}

export function conversationTitle(chat: Conversation, index: number): string {
  const message = chat.messages.find(message => message.role === 'user')
  const first = message ? message.content || message.images?.[0]?.name || '' : chat.draft || chat.draftImages?.[0]?.name || ''
  return first.replace(/\s+/gu, ' ').trim().slice(0, 54) || `Чат ${index + 1}`
}
