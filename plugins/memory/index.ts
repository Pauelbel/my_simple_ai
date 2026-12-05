import { UserMemory, localMemoryEndpoint, memoryContext } from './memory.ts'
import type { ExtractMemory, MemoryCategory, MemoryFact } from './memory.ts'

export const memoryStorageKey = 'my-simple-ai.plugins.memory.v1'
export type MemoryStorage = Pick<Storage, 'getItem' | 'removeItem'> & {
  setItem: (key: string, value: string) => void | Promise<void>
}

/** One instance per profile. No global storage, network client, or chat hooks. */
export class MemoryPlugin {
  private storage: MemoryStorage
  private session?: { memory: UserMemory; cancellation: AbortController }

  constructor(storage: MemoryStorage) {
    this.storage = storage
  }

  setEnabled(enabled: boolean) {
    if (!enabled) {
      const session = this.session
      this.session = undefined
      session?.cancellation.abort()
      return
    }
    if (this.session) return
    const cancellation = new AbortController()
    const assertActive = () => cancellation.signal.throwIfAborted()
    const memory = new UserMemory({
      read: async () => {
        assertActive()
        const raw = this.storage.getItem(memoryStorageKey)
        if (raw === null) return null
        if (raw.length > 128 * 1024) throw Error('Memory data is too large')
        return JSON.parse(raw)
      },
      write: async state => {
        assertActive()
        await this.storage.setItem(memoryStorageKey, JSON.stringify(state))
      },
    })
    this.session = { memory, cancellation }
  }

  /** Invoke only on explicit host-confirmed full removal, never on disable. */
  clearData() {
    this.setEnabled(false)
    this.storage.removeItem(memoryStorageKey)
  }

  private async whenEnabled<T>(fallback: T, perform: (memory: UserMemory, signal: AbortSignal) => Promise<T>): Promise<T> {
    const session = this.session
    if (!session) return fallback
    try {
      const result = await perform(session.memory, session.cancellation.signal)
      return this.session === session ? result : fallback
    } catch (reason) {
      if (this.session !== session) return fallback
      throw reason
    }
  }

  list() {
    return this.whenEnabled<MemoryFact[]>([], memory => memory.list())
  }

  add(category: MemoryCategory, text: string) {
    return this.whenEnabled(false, memory => memory.add(category, text))
  }

  edit(id: string, category: MemoryCategory, text: string) {
    return this.whenEnabled(false, memory => memory.edit(id, category, text))
  }

  remove(id: string) {
    return this.whenEnabled(false, memory => memory.remove(id))
  }

  async context(endpoint: string, question: string) {
    if (!localMemoryEndpoint(endpoint)) return ''
    return this.whenEnabled('', async memory => memoryContext(endpoint, question, await memory.list()))
  }

  extract(endpoint: string, message: string, infer: ExtractMemory) {
    return this.whenEnabled(false, (memory, session) => memory.extract(endpoint, message, request => {
      session.throwIfAborted()
      return infer({ ...request, signal: AbortSignal.any([session, request.signal]) })
    }))
  }
}
