export type ChatStorage = Pick<Storage, 'getItem' | 'setItem'>
export type ChatMessage = { role: 'user' | 'assistant'; content: string }
export type ChatModelMessage = ChatMessage | { role: 'system'; content: string }
export type ChatModel = (request: { messages: ChatModelMessage[] }) => Promise<string>
export type ChatSkill = { id: string; name: string; text: string }
export type Conversation = { id: string; draft: string; messages: ChatMessage[] }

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
  listSkills(): ChatSkill[]
  saveSkill(skill: ChatSkill): void
  deleteSkill(id: string): void
  reply(id: string, text: string, options?: { skillId?: string; context?: string }): Promise<string>
}