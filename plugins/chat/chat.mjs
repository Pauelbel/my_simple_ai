export const chatStorageKey = 'my-simple-ai.plugins.chat.v1'

const maxChars = 4_000_000
const maxText = 24_000
const maxItems = 100
const maxMessages = 240
const boundedText = (value, limit = maxText) => typeof value === 'string' && value.length <= limit

function checkedText(value, label, limit = maxText) {
  if (!boundedText(value, limit)) throw Error(label + ': слишком длинный текст или неверный формат.')
  return value
}

const isMessage = item => (item?.role === 'user' || item?.role === 'assistant') && boundedText(item.content)

function images(items) {
  if (!Array.isArray(items) || items.length > 4 || !items.every(image =>
    typeof image?.id === 'string' && /^[0-9a-f]{32}$/.test(image.id) && boundedText(image.name, 255))) {
    throw Error('Выберите до четырёх изображений PNG, JPEG или WebP.')
  }
  return items.map(({id,name}) => ({id,name}))
}

function asConversation(item, legacy = false) {
  if (!boundedText(item?.id, 100) || !item.id || !boundedText(item.draft) || !Array.isArray(item.messages)) return null
  if (!legacy && (item.messages.length > maxMessages || !item.messages.every(isMessage))) return null
  return {
    id: item.id, draft: item.draft,
    ...(!legacy && item.draftImages?.length ? {draftImages:images(item.draftImages)} : {}),
    messages: (legacy ? item.messages.filter(isMessage).slice(-maxMessages) : item.messages)
      .map(({ role, content, images:photos }) => ({ role, content,
        ...(!legacy && role === 'user' && photos?.length ? {images:images(photos)} : {}) })),
  }
}

function asSkill(item) {
  if (!item || typeof item.id !== 'string' || !/^[a-z0-9][a-z0-9-]{0,63}$/.test(item.id) ||
      !boundedText(item.name, 120) || !item.name.trim() || !boundedText(item.text) || !item.text.trim()) return null
  return { id: item.id, name: item.name.trim(), text: item.text.trim() }
}

// The legacy store used several model-scoped groups, including a canonical "all" group.
// Import is opt-in. Media, native traces and model settings are not part of this text slice.
export function importLegacyHistory(data) {
  if (!data || typeof data !== 'object' || Array.isArray(data)) return { selectedId: '', chats: [] }
  const groups = Object.entries(data).filter(([key]) => key !== 'all').map(([, group]) => group)
  if (Object.hasOwn(data, 'all')) groups.push(data.all)
  const chatsById = new Map()
  for (const group of groups) {
    if (!Array.isArray(group?.chats)) continue
    for (const item of group.chats) {
      const chat = asConversation(item, true)
      if (chat) chatsById.set(chat.id, chat)
    }
  }
  const chats = [...chatsById.values()].slice(-maxItems)
  const selection = data.all?.selectedId
  return { selectedId: chats.some(chat => chat.id === selection) ? selection : chats[0]?.id ?? '', chats }
}

function read(storage) {
  const serialized = storage.getItem(chatStorageKey)
  if (serialized == null) return { version: 1, chats: [], skills: [] }
  try {
    if (!boundedText(serialized, maxChars)) throw Error()
    const saved = JSON.parse(serialized)
    if (saved?.version !== 1 || !Array.isArray(saved.chats) || !Array.isArray(saved.skills) ||
        saved.chats.length > maxItems || saved.skills.length > maxItems) throw Error()
    const chats = saved.chats.map(item => asConversation(item))
    const skills = saved.skills.map(asSkill)
    if (chats.some(item => !item) || skills.some(item => !item) ||
        new Set(chats.map(item => item.id)).size !== chats.length ||
        new Set(skills.map(item => item.id)).size !== skills.length) throw Error()
    return { version: 1, chats, skills, browser:saved.browser, tabs:saved.tabs, selectedId: chats.some(chat => chat.id === saved.selectedId) ? saved.selectedId : undefined }
  } catch {
    // Refuse to overwrite an unreadable or newer store.
    throw Error('Хранилище чата повреждено или имеет неподдерживаемый формат.')
  }
}

export function createChatPlugin({ storage, model } = {}) {
  if (typeof storage?.getItem !== 'function' || typeof storage?.setItem !== 'function') {
    throw Error('Для чата нужно локальное хранилище.')
  }
  // Resource reads do not depend on a model (or any other plugin).
  const pending = new Set()

  function change(update) {
    const next = read(storage)
    const result = update(next)
    const serialized = JSON.stringify(next)
    if (serialized.length > maxChars) throw Error('Хранилище чата заполнено. Удали ненужный диалог или навык.')
    storage.setItem(chatStorageKey, serialized)
    return result
  }

  function locate(chats, id) {
    const chat = chats.find(item => item.id === id)
    if (!chat) throw Error('Диалог не найден.')
    return chat
  }

  return {
    createConversation() {
      return change(state => {
        const { chats } = state
        if (chats.length >= maxItems) throw Error('Достигнут предел числа диалогов.')
        const id = globalThis.crypto.randomUUID()
        chats.push({ id, draft: '', messages: [] })
        state.selectedId = id
        return id
      })
    },
    selectedConversation: () => read(storage).selectedId ?? '',
    selectConversation(id) {
      change(state => { locate(state.chats, id); state.selectedId = id })
    },
    listConversations: () => read(storage).chats,
    getConversation: id => locate(read(storage).chats, id),
    deleteConversation(id) {
      change(state => {
        locate(state.chats, id)
        state.chats = state.chats.filter(item => item.id !== id)
      })
    },
    saveDraft(id, text) {
      change(({ chats }) => { locate(chats, id).draft = checkedText(text, 'Черновик') })
    },
    setImages(id, items) {
      change(({chats}) => { locate(chats,id).draftImages = images(items) })
    },
    browser: () => read(storage).browser,
    setBrowser(settings) { change(state => {state.browser = settings}) },
    tabs: () => read(storage).tabs,
    setTabs(tabs) { change(state => {state.tabs = tabs}) },
    listSkills: () => read(storage).skills,
    saveSkill(skill) {
      const safe = asSkill(skill)
      if (!safe) throw Error('Проверь идентификатор, название и текст навыка.')
      change(({ skills }) => {
        const index = skills.findIndex(item => item.id === safe.id)
        if (index >= 0) skills[index] = safe
        else {
          if (skills.length >= maxItems) throw Error('Достигнут предел числа навыков.')
          skills.push(safe)
        }
      })
    },
    deleteSkill(id) {
      change(state => { state.skills = state.skills.filter(item => item.id !== id) })
    },
    async reply(id, text, { skillId, context, respond = model } = {}) {
      if (typeof respond !== 'function') throw Error('Подключи и выбери модель для ответа.')
      if (pending.has(id)) throw Error('Запрос в этом диалоге уже выполняется.')
      const content = checkedText(text, 'Сообщение').trim()
      const state = read(storage)
      const chat = locate(state.chats, id)
      if (!content && !chat.draftImages?.length) throw Error('Напиши сообщение.')
      const messages = []
      if (skillId !== undefined) {
        const skill = state.skills.find(item => item.id === skillId)
        if (!skill) throw Error('Навык не найден.')
        messages.push({ role: 'system', content: 'Выбранный навык «' + skill.name + '»:\n' + skill.text })
      }
      if (context !== undefined) {
        const extra = checkedText(context, 'Дополнительный контекст').trim()
        if (extra) messages.push({ role: 'system', content: 'Дополнительный контекст:\n' + extra })
      }
      const user = { role: 'user', content, ...(chat.draftImages?.length ? {images:chat.draftImages} : {}) }
      const recent = []
      let historyChars = 0
      for (const message of chat.messages.slice(-30).reverse()) {
        historyChars += message.content.length
        if (historyChars > 48_000) break
        recent.unshift(message)
      }
      messages.push(...recent, { ...user })
      pending.add(id)
      try {
        const answer = checkedText(await respond({ messages }), 'Ответ модели').trim()
        if (!answer) throw Error('Модель вернула пустой ответ.')
        change(({ chats }) => {
          const latest = locate(chats, id)
          latest.messages = [...latest.messages, user, { role: 'assistant', content: answer }].slice(-maxMessages)
          if (chat.draftImages && JSON.stringify(latest.draftImages) === JSON.stringify(chat.draftImages)) delete latest.draftImages
          if (latest.draft === chat.draft && latest.draft.trim() === content) latest.draft = ''
        })
        return answer
      } finally { pending.delete(id) }
    },
  }
}