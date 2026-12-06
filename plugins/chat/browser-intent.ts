export type Role = 'button' | 'link' | 'control' | 'field' | 'select' | 'text'
type Locator = { by: 'htmlId' | 'testId' | 'name'; value: string }
export type Target = { role: Role; label?: string; id?: string; locator?: Locator }
export type BrowserStep =
  | { kind: 'find' | 'highlight' | 'click'; target: Target }
  | { kind: 'fill' | 'select'; target: Target; value: string }
  | { kind: 'scroll'; direction: 'up' | 'down' | 'top' | 'bottom' }
  | { kind: 'read' | 'clear' }

const quote = /«([^»]*)»|„([^“]*)“|“([^”]*)”|"([^"]*)"/gu
const lead = /^(?:(?:пожалуйста|можешь|можете|давай|давайте),?\s+)*/iu
const command = /^(?:нажми(?:те)?|кликни(?:те)?|открой(?:те)?\s+ссылку|перейди(?:те)?\s+(?:по\s+)?ссылк[еу]|выдели(?:те)?|подсвети(?:те)?|пометь(?:те)?|найди(?:те)?|заполни(?:те)?|введи(?:те)?|выбери(?:те)?|прокрути(?:те)?|прочитай(?:те)?|сними(?:те)?\s+подсветку|убери(?:те)?\s+подсветку|очисти(?:те)?\s+подсветку)(?:\s|$)/iu

export function withoutQuotedText(text: string): string {
  return text.replace(quote, ' ')
}

export function isBrowserRequest(text: string): boolean {
  const normalized = text.replace(lead, '')
  if (!command.test(normalized)) return false
  if (/^(?:прочитай|найди|выдели|пометь)/iu.test(normalized)) {
    return /(?:страниц|сайт|на\s+экран|кнопк|ссылк|пол[еяи]|подсвет|ж[её]лт|элемент|заголов|текст|пункт|видим)/iu.test(normalized)
  }
  if (/^выбери/iu.test(normalized)) return /(?:вариант|списк|пол[еяи]|меню)/iu.test(normalized)
  return true
}

function splitSteps(text: string): string[] {
  const segments: string[] = []
  let start = 0
  const protectedQuotes = [...text.matchAll(quote)].map(match => [match.index, match.index + match[0].length])
  for (const match of text.matchAll(/\s*;\s*|\s*[,\n]?\s+(?:и\s+)?(?:затем|потом|после этого)\s+|\s+и\s+(?=(?:нажми|кликни|найди|заполни|введи|выбери|прокрути|прочитай|подсвети|выдели|пометь|сними|убери|очисти|открой|перейди)(?:те)?(?!\p{L}))/giu)) {
    if (protectedQuotes.some(([left, right]) => match.index >= left && match.index < right)) continue
    segments.push(text.slice(start, match.index).trim())
    start = match.index + match[0].length
  }
  segments.push(text.slice(start).trim())
  return segments.filter(Boolean)
}

function targetRole(text: string, fallback: Role): Role {
  if (/ссылк/iu.test(text)) return 'link'
  if (/спис[ко]|меню/iu.test(text)) return 'select'
  if (/(?:^|\s)(?:поле|поля|полей|ввод)(?:\s|$)/iu.test(text)) return 'field'
  if (/кноп(?:к|очк)/iu.test(text)) return 'button'
  if (/текст|заголов/iu.test(text)) return 'text'
  return fallback
}

function parseStep(source: string): BrowserStep | null {
  const text = source.replace(lead, '').trim()
  const values = [...text.matchAll(quote)].map(match => match.slice(1).find(part => part !== undefined) ?? '')
  const outside = withoutQuotedText(text)
  if (/(?:^|\s)(?:проверь|убедись|ожидается|сравни|напиши|изучи|опиши|расскажи|ответь|сообщи|почему|объясни|дай|перескажи|составь|сгенерируй|проанализируй)(?:\s|$)/iu.test(outside)) return null
  const [first, second] = values
  if (/^(?:сними|убери|очисти)(?:те)?\s+подсветку(?:\s|[.!?]|$)/iu.test(text)) return { kind: 'clear' }
  if (/^прокрути(?:те)?(?:\s|$)/iu.test(text)) {
    const direction = /(?:до\s+конца|в\s+конец|в\s+самый\s+низ)/iu.test(outside) ? 'bottom'
      : /(?:до\s+начала|в\s+начало|в\s+самый\s+верх)/iu.test(outside) ? 'top'
      : /(?:вверх|выше)/iu.test(outside) ? 'up'
      : /(?:вниз|ниже)/iu.test(outside) ? 'down' : null
    return direction ? { kind: 'scroll', direction } : null
  }
  if (/^прочитай(?:те)?\s+/iu.test(text) && isBrowserRequest(text)) return { kind: 'read' }
  if (/^(?:выдели|подсвети|пометь|найди)(?:те)?(?:\s|$)/iu.test(text)) {
    const kind = /^найди/iu.test(text) ? 'find' : 'highlight'
    const role = targetRole(outside, 'text')
    const unquoted = text.match(/^(?:выдели|подсвети|пометь|найди)(?:те)?\s+(?:кнопку|ссылку|поле|заголовок|текст)\s+(.+?)(?:\s+ж[её]лтым(?:\s+цветом)?)?[.!?]?$/iu)?.[1]
    const label = (first ?? unquoted)?.trim()
    const plural = /(?:все\s+|видимые\s+)?(?:кнопки|ссылки|поля|заголовки|списки)(?:\s|[.!?]|$)/iu.test(outside)
    return label || plural ? { kind, target: { role, label } } : null
  }
  if (/^(?:нажми|кликни|открой|перейди)(?:те)?(?:\s|$)/iu.test(text)) {
    const match = text.match(/^(нажми|кликни|открой|перейди)(?:те)?\s+(?:(?:на|по)\s+)?(?:(кнопку|кнопочку|кнопке|кнопочке|ссылку|ссылке)\s+)?(.+?)[.!?]?$/iu)
    if (!match) return null
    const [, verb, type, unquoted] = match
    const role = /^ссылк/iu.test(type ?? '') || /^(?:открой|перейди)$/iu.test(verb) ? 'link'
      : type ? 'button' : 'control'
    const label = (first ?? unquoted).trim()
    return label && (first || !/^(?:кнопку|кнопочку|ссылку|сюда|туда)$/iu.test(label))
      ? { kind: 'click', target: { role, label } } : null
  }
  if (/^(?:заполни|введи)(?:те)?(?:\s|$)/iu.test(text) && first && second !== undefined) {
    const valueFirst = /^введи/iu.test(text)  && /\sв\s+(?:поле\s*)?$/iu.test(text.slice(0, [...text.matchAll(quote)][1].index))
    return { kind: 'fill', target: { role: 'field', label: valueFirst ? second : first }, value: valueFirst ? first : second }
  }
  if (/^выбери(?:те)?(?:\s|$)/iu.test(text) && first && second !== undefined) {
    const labelFirst = /^выбери(?:те)?\s+(?:в\s+)?(?:списке|поле|меню)/iu.test(text)
    return { kind: 'select', target: { role: 'select', label: labelFirst ? first : second }, value: labelFirst ? second : first }
  }
  return null
}

export function parseBrowserSteps(text: string): BrowserStep[] | null {
  const parts = splitSteps(text)
  if (!parts.length) return null
  const steps = parts.map(parseStep)
  return steps.every(step => step !== null) ? steps : null
}
