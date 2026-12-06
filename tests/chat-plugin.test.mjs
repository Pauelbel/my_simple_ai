import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createChatPlugin, importLegacyHistory } from '../plugins/chat/chat.mjs'

const store = () => {
  const values = new Map()
  return {
    getItem: key => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: key => values.delete(key),
  }
}

test('history and skills work offline, and a missing model does not mutate history', async () => {
  const storage = store()
  const chat = createChatPlugin({ storage })
  const id = chat.createConversation()
  chat.saveSkill({ id: 'plain-text', name: 'Plain text', text: 'Write concise paragraphs.' })
  chat.saveDraft(id, 'unsent draft')
  await assert.rejects(chat.reply(id, 'Hello'), /модель/)
  const restored = createChatPlugin({ storage })
  assert.equal(restored.getConversation(id).draft, 'unsent draft')
  assert.deepEqual(restored.getConversation(id).messages, [])
  assert.equal(restored.listSkills()[0].id, 'plain-text')
})

test('only an explicitly chosen skill and context are sent to the model', async () => {
  const calls = []
  const chat = createChatPlugin({ storage: store(), model: async request => { calls.push(request); return 'Done' } })
  const id = chat.createConversation()
  chat.saveSkill({ id: 'clear', name: 'Clear', text: 'Use plain words.' })
  chat.saveSkill({ id: 'private', name: 'Private', text: 'Do not include this.' })
  await chat.reply(id, 'First')
  assert.deepEqual(calls[0], { messages: [{ role: 'user', content: 'First' }] })
  await chat.reply(id, 'Second', { skillId: 'clear', context: 'Opt-in context.' })
  assert.deepEqual(calls[1].messages, [
    { role: 'system', content: 'Выбранный навык «Clear»:\nUse plain words.' },
    { role: 'system', content: 'Дополнительный контекст:\nOpt-in context.' },
    { role: 'user', content: 'First' },
    { role: 'assistant', content: 'Done' },
    { role: 'user', content: 'Second' },
  ])
  assert.equal(chat.getConversation(id).messages.length, 4)
})

test('failed confirmation and concurrent requests cannot erase a draft', async () => {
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
  await assert.rejects(chat.reply(id, 'hello', { skillId: 'missing' }), /Навык/)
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

test('photo-only turns survive failed sends and restart with browser preferences intact', async () => {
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
  restored.setBrowser({budget:3,disabled:['click']})
  assert.deepEqual(createChatPlugin({storage}).browser(), {budget:3,disabled:['click']})
})
