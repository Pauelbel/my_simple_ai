import assert from 'node:assert/strict'
import { test } from 'node:test'
import { chatStorageKey, createChatPlugin, importLegacyHistory } from '../plugins/chat/chat.mjs'

const store = () => {
  const values = new Map()
  return {
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: key => values.delete(key),
  }
}

test('history works offline, and a missing model does not mutate history', async () => {
  const storage = store()
  const chat = createChatPlugin({ storage })
  const id = chat.createConversation()
  chat.saveDraft(id, 'unsent draft')
  await assert.rejects(chat.reply(id, 'Hello'), /модель/)
  const restored = createChatPlugin({ storage })
  assert.equal(restored.getConversation(id).draft, 'unsent draft')
  assert.deepEqual(restored.getConversation(id).messages, [])
})

test('only explicitly supplied context is sent to the model', async () => {
  const calls = []
  const chat = createChatPlugin({ storage: store(), model: async request => { calls.push(request); return 'Done' } })
  const id = chat.createConversation()
  await chat.reply(id, 'First')
  assert.deepEqual(calls[0], { messages: [{ role: 'user', content: 'First' }] })
  await chat.reply(id, 'Second', { context: 'Opt-in context.' })
  assert.deepEqual(calls[1].messages, [
    { role: 'system', content: 'Дополнительный контекст:\nOpt-in context.' },
    { role: 'user', content: 'First' },
    { role: 'assistant', content: 'Done' },
    { role: 'user', content: 'Second' },
  ])
  assert.equal(chat.getConversation(id).messages.length, 4)
})

test('empty responses and concurrent requests cannot erase a draft', async () => {
  let complete
  const chat = createChatPlugin({ storage: store(), model: () => new Promise(resolve => { complete = resolve }) })
  const id = chat.createConversation()
  chat.saveDraft(id, 'draft')
  const pending = chat.reply(id, 'hello')
  await assert.rejects(chat.reply(id, 'second'), /выполняется/)
  complete('   ')
  await assert.rejects(pending, /пустой/)
  assert.equal(chat.getConversation(id).draft, 'draft')
  assert.deepEqual(chat.getConversation(id).messages, [])
  assert.deepEqual(chat.getConversation(id).messages, [])
})

test('deleting a conversation in progress cannot resurrect it', async () => {
  let complete
  const chat = createChatPlugin({ storage: store(), model: () => new Promise(resolve => { complete = resolve }) })
  const id = chat.createConversation()
  const pending = chat.reply(id, 'hello')
  chat.deleteConversation(id)
  complete('response')
  await assert.rejects(pending, /не найден/)
  assert.deepEqual(chat.listConversations(), [])
})

test('explicit legacy import takes text history only and skips malformed records', () => {
  const chats = importLegacyHistory({
    modelA: { chats: [{ id: 'first', draft: 'older', messages: [] }] },
    all: { selectedId: 'first', chats: [{ id: 'first', draft: 'current', messages: [
      { role: 'user', content: 'Hello', trace: [{ request: 'do not retain' }], images: [{ preview: 'irrelevant' }] },
      { role: 'system', content: 'ignore' }, null,
    ] }, { id: 'bad', messages: 'not an array' }] },
  })
  assert.deepEqual(chats, { selectedId: 'first', chats: [
    { id: 'first', draft: 'current', messages: [{ role: 'user', content: 'Hello' }] },
  ] })
})

test('photo-only turns survive failed sends and restart', async () => {
  const storage = store()
  const chat = createChatPlugin({storage, model: async () => { throw Error('offline') }})
  const id = chat.createConversation()
  const photo = { id:'a'.repeat(32), name:'example.png' }
  chat.setImages(id, [photo])
  assert.throws(() => chat.setImages(id, [{...photo,id:'../../file'}]))
  assert.throws(() => chat.setImages(id, Array(5).fill(photo)))
  await assert.rejects(chat.reply(id,''),/offline/)
  const restored = createChatPlugin({storage, model: async ({messages}) => {
    assert.deepEqual(messages.at(-1).images, [photo])
    return 'Ответ'
  }})
  assert.deepEqual(restored.getConversation(id).draftImages, [photo])
  await restored.reply(id,'')
  assert.deepEqual(restored.getConversation(id).messages[0].images, [photo])
  assert.equal(restored.getConversation(id).draftImages?.length ?? 0, 0)
})

test('old preferences stay inert across edits and are never sent to a model', async () => {
  const storage = store()
  const original = { version: 1, selectedId: 'c', chats: [{id:'c', draft:'text', messages:[]}],
    tabs: { selected:'private' }, skills: [{id:'old', name:'old', text:'private'}], browser:{budget:1} }
  storage.setItem(chatStorageKey, JSON.stringify(original))
  const chat = createChatPlugin({storage, model: async ({messages}) => {
    assert.deepEqual(messages, [{role:'user', content:'text'}])
    return 'ok'
  }})
  assert.equal(chat.selectedConversation(), 'c')
  assert.equal(chat.setBrowser, undefined)
  assert.equal(chat.saveSkill, undefined)
  await chat.reply('c','text')
  const saved = JSON.parse(storage.getItem(chatStorageKey))
  assert.deepEqual(saved.skills, original.skills)
  assert.deepEqual(saved.tabs, original.tabs)
  assert.equal(saved.chats[0].messages.length, 2)
})
