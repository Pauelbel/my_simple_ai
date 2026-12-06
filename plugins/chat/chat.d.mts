import type { ChatImage } from './chat-images'
export type ChatStorage = Pick<Storage, 'getItem' | 'setItem'>
export type ChatMessage = { role: 'user' | 'assistant'; content: string; images?: ChatImage[] }
export type ChatModelMessage = ChatMessage | { role: 'system'; content: string }
export type ChatModel = (request: { messages: ChatModelMessage[] }) => Promise<string>
export type Conversation = { id: string; draft: string; draftImages?: ChatImage[]; messages: ChatMessage[] }

export function importLegacyHistory(data: unknown): { selectedId: string; chats: Conversation[] }
export const chatStorageKey: string
export function createChatPlugin(options: { storage: ChatStorage; model?: ChatModel }): {
  createConversation(): string
  selectedConversation(): string
  selectConversation(id: string): void
  listConversations(): Conversation[]
  getConversation(id: string): Conversation
  deleteConversation(id: string): void
  saveDraft(id: string, text: string): void
  setImages(id:string, images:ChatImage[]): void
  reply(id: string, text: string, options?: { context?: string }): Promise<string>
}