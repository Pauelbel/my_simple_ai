import type { BrowserSettings } from './browser-settings'
import type { ChatImage } from './chat-images'
export type Tabs = { tabs: {id:string; url:string}[]; selected:string }
export type ChatStorage = Pick<Storage, 'getItem' | 'setItem'>
export type ChatMessage = { role: 'user' | 'assistant'; content: string; images?: ChatImage[] }
export type ChatModelMessage = ChatMessage | { role: 'system'; content: string }
export type ChatModel = (request: { messages: ChatModelMessage[] }) => Promise<string>
export type ChatSkill = { id: string; name: string; text: string }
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
  browser(): BrowserSettings | undefined
  setBrowser(settings: BrowserSettings): void
  tabs(): Tabs | undefined
  setTabs(tabs: Tabs): void
  listSkills(): ChatSkill[]
  saveSkill(skill: ChatSkill): void
  deleteSkill(id: string): void
  reply(id: string, text: string, options?: { skillId?: string; context?: string; respond?:ChatModel }): Promise<string>
}