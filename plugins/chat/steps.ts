import type { BrowserStep } from './browser-intent'
import type { StepResult } from './chat-task'

export function summarizeStep(action: BrowserStep, { count, names, state }: StepResult): string {
    const target = names[0] ? ` «${names[0].slice(0, 130)}»` : ''
    switch (action.kind) {
      case 'find': return `Найдено элементов: ${count}.${names.length ? ' ' + names.join(' · ').slice(0, 360) : ''}`
      case 'highlight': return `Подсвечено жёлтым. Элементов: ${count}.`
      case 'clear': return count ? `Подсветка снята. Элементов: ${count}.` : 'Активной подсветки нет.'
      case 'click': return `Нажат элемент${target}.${state?.title ? ' Сейчас открыто: ' + state.title + '.' : ''}`
      case 'fill': return `Заполнено поле${target}.`
      case 'select': return `В списке${target} выбран вариант «${action.value}».`
      case 'scroll': return count ? 'Страница прокручена.' : 'Положение страницы не изменилось.'
      case 'read': return state ? [state.title, state.text.slice(0, 1000)].filter(Boolean).join('\n') || 'В видимой области нет текста.' : 'Страница недоступна.'
    }
  }
