const editorLabels: Record<string, string> = {
  bold: 'Полужирный',
  italic: 'Курсив',
  strikethrough: 'Зачёркнутый',
  code: 'Код в строке',
  'bullet-list': 'Маркированный список',
  'ordered-list': 'Нумерованный список',
  'task-list': 'Список задач',
  link: 'Вставить или изменить ссылку',
  image: 'Вставить изображение',
  table: 'Вставить таблицу',
  'code-block': 'Блок кода',
  quote: 'Цитата',
  hr: 'Разделительная линия',
}

const controls = [
  ['.top-bar-heading-button', 'Выбрать тип блока'],
  ['.milkdown-code-block .language-button', 'Выбрать язык кода'],
  ['.milkdown-code-block .copy-button', 'Скопировать код'],
  ['.milkdown-code-block .search-input', 'Поиск языка кода'],
  ['.milkdown-code-block .clear-icon', 'Очистить поиск языка'],
  ['.link-edit .input-area', 'Адрес ссылки'],
  ['.link-edit .confirm', 'Подтвердить адрес ссылки'],
  ['.link-preview .link-icon', 'Скопировать ссылку'],
  ['.link-preview .link-edit-button', 'Изменить ссылку'],
  ['.link-preview .link-remove-button', 'Удалить ссылку'],
  ['.milkdown-block-handle .operation-item:first-child', 'Добавить блок'],
  ['.milkdown-block-handle .operation-item:last-child', 'Перетащить блок'],
  ['[data-role="col-drag-handle"]', 'Выбрать или переместить столбец'],
  ['[data-role="row-drag-handle"]', 'Выбрать или переместить строку'],
  ['[data-role="col-drag-handle"] button:nth-child(1)', 'Выровнять столбец по левому краю'],
  ['[data-role="col-drag-handle"] button:nth-child(2)', 'Выровнять столбец по центру'],
  ['[data-role="col-drag-handle"] button:nth-child(3)', 'Выровнять столбец по правому краю'],
  ['[data-role="col-drag-handle"] button:nth-child(4)', 'Удалить столбец'],
  ['[data-role="row-drag-handle"] button', 'Удалить строку'],
  ['[data-role="x-line-drag-handle"] button', 'Добавить строку'],
  ['[data-role="y-line-drag-handle"] button', 'Добавить столбец'],
]

// Crepe exposes toolbar icons but does not pass accessible names to the top-bar buttons.
export function labelTopBarIcon(key: string, icon: string): string {
  return editorLabels[key] ? icon.replace('<svg', `<svg data-note-control="${key}"`) : icon
}

export function labelEditorControls(root: HTMLElement): () => void {
  const iconSelector = '.top-bar-item [data-note-control]'
  const controlSelector = controls.map(([selector]) => selector).join(', ')
  const selector = `${iconSelector}, ${controlSelector}`
  const changingLabel = '.top-bar-heading-button, .language-button'

  function label(element: Element, title: string, name = title) {
    if (element.getAttribute('title') !== title) element.setAttribute('title', title)
    if (element.getAttribute('aria-label') !== name) element.setAttribute('aria-label', name)
  }

  function update(element: Element) {
    if (element.matches(iconSelector)) {
      const button = element.closest('button')
      const text = editorLabels[element.getAttribute('data-note-control') ?? '']
      if (button && text) label(button, text)
      return
    }
    const text = controls.find(([control]) => element.matches(control))?.[1]
    if (text) {
      const name = element.matches(changingLabel) ? element.textContent?.trim() : ''
      label(element, text, name ? `${text}. ${name}` : text)
    }
  }

  function updateSubtree(element: Element) {
    if (element.matches(selector)) update(element)
    for (const control of element.querySelectorAll(selector)) update(control)
  }

  const observer = new MutationObserver((records) => {
    for (const { target, addedNodes } of records) {
      if (!(target instanceof Element) || target.closest('.cm-editor') || !root.contains(target)) continue
      const button = target.closest(changingLabel)
      if (button) update(button)
      for (const node of addedNodes) {
        if (node instanceof Element && root.contains(node) && !node.matches('.cm-editor')) updateSubtree(node)
      }
    }
  })
  updateSubtree(root)
  observer.observe(root, { childList: true, subtree: true })
  return () => observer.disconnect()
}
