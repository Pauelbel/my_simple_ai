import { mount } from 'svelte'
import { pythonDraftIssue } from './python-draft'
import { runChatTask } from './chat-task'
import { start } from '../plugin-ui'
import ChatPreview from './ChatPreview.svelte'
import type { ChatModel } from './chat.mjs'

start('chat', ({ init, target, request, save }) => {
  let current = init.stored
  const storage = {
    getItem: () => current,
    setItem: (_key: string, value: string) => {
      current = value
      void save(value).catch(() => { /* The shared storage notice shows the failure. */ })
    },
  }
  const model: ChatModel | undefined = init.modelEnabled && init.modelProfile?.server && init.modelProfile.model
    ? ({ messages }) => {
      const last = messages.at(-1)
      if (last?.role === 'user' && last.images?.length) return request<string>('image-reply', {...init.modelProfile, messages})
      return request<string>('model-reply', {messages:messages.map(({role,content}) => ({role,content}))})
    } : undefined
  const memory = init.memoryEnabled && model ? {
    getContext: (prompt: string) => request<string>('memory-context', {prompt}),
    observe: ({prompt}: {prompt: string}) => request<void>('memory-observe', {prompt}),
  } : undefined
  mount(ChatPreview, {target, props: {storage, model, memory, request, runChatTask, pythonDraftIssue, view: init.view === 'settings' ? 'settings' : 'workspace', modelName: model ? init.modelProfile.model : ''}})
})
