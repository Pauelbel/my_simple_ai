export type ChatMessage = { role: 'user' | 'assistant'; content: string; local?: true }
export type Conversation = { id: string; messages: ChatMessage[]; draft: string; pageTopic: boolean }
export type ChatGroup = { selectedId: string; chats: Conversation[] }
export type ChatHistory = Record<string, ChatGroup>

const storageKey = 'my-simple-ai-conversations-v1'

export function newConversation(): Conversation {
  return { id: crypto.randomUUID(), messages: [], draft: '', pageTopic: false }
}

function isMessage(value: unknown): value is ChatMessage {
  if (!value || typeof value !== 'object') return false
  const message = value as Partial<ChatMessage>
  return (message.role === 'user' || message.role === 'assistant') && typeof message.content === 'string'
}

export function loadChatHistory(): ChatHistory {
  try {
    const stored = JSON.parse(localStorage.getItem(storageKey) ?? '{}') as Record<string, unknown>
    return Object.fromEntries(Object.entries(stored).flatMap(([key, value]) => {
      const group = value as Partial<ChatGroup> | null
      if (!Array.isArray(group?.chats)) return []
      const chats = group.chats.filter(chat => chat && typeof chat.id === 'string'
        && typeof chat.draft === 'string' && Array.isArray(chat.messages)).map(chat => ({
        id: chat.id, draft: chat.draft, pageTopic: chat.pageTopic === true,
        messages: chat.messages.filter(isMessage),
      }))
      const selectedId = chats.find(chat => chat.id === group.selectedId)?.id ?? chats[0]?.id ?? ''
      return [[key, { selectedId, chats }]]
    }))
  } catch {
    return {}
  }
}

export function saveChatHistory(history: ChatHistory): boolean {
  try {
    localStorage.setItem(storageKey, JSON.stringify(history))
    return true
  } catch {
    return false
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
    && /^(?:а(?: |$)|и(?: |$)|ещ[её] |теперь |уточни(?: |$)|продолжи(?: |$)|подробнее(?: |$)|где |почему |кто |когда |что (?:дальше|там|ещ[её])|перескажи |сократи |выдели |and |what about |tell me more)/u.test(text)
}

export function conversationTitle(chat: Conversation, index: number): string {
  const first = chat.messages.find(message => message.role === 'user')?.content ?? chat.draft
  return first.replace(/\s+/gu, ' ').trim().slice(0, 54) || `Чат ${index + 1}`
}
