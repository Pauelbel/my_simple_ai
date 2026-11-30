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
  function label(element: Element, title: string, name = title) {
    if (element.getAttribute('title') !== title) element.setAttribute('title', title)
    if (element.getAttribute('aria-label') !== name) element.setAttribute('aria-label', name)
  }

  function update() {
    for (const icon of root.querySelectorAll<SVGElement>('.top-bar-item [data-note-control]')) {
      const button = icon.closest('button')
      const text = editorLabels[icon.dataset.noteControl ?? '']
      if (button && text) label(button, text)
    }
    for (const [selector, text] of controls) {
      for (const control of root.querySelectorAll(selector)) {
        const visibleName = control.matches('.top-bar-heading-button, .language-button')
          ? control.textContent?.trim() : ''
        label(control, text, visibleName ? `${text}. ${visibleName}` : text)
      }
    }
  }

  const observer = new MutationObserver(update)
  observer.observe(root, { childList: true, subtree: true })
  return () => observer.disconnect()
}
