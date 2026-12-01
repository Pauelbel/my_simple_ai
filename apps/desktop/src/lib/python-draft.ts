import { languages } from '@codemirror/language-data'

const seleniumLocators = new Set([
  'ID', 'NAME', 'XPATH', 'CSS_SELECTOR', 'CLASS_NAME', 'TAG_NAME', 'LINK_TEXT', 'PARTIAL_LINK_TEXT',
])

export async function pythonDraftIssue(markdown: string): Promise<string | undefined> {
  const blocks = [...markdown.matchAll(/^```(?:python|py)[ \t]*\r?\n([\s\S]*?)^```[ \t]*$/gimu)]
  if (!blocks.length && /^\s*(?:from|import)\s+(?:selenium|playwright)\b/mu.test(markdown)) {
    return 'Помести весь Python-код в один законченный блок с пометкой python.'
  }
  if (!blocks.length) return
  const python = languages.find(language => language.name === 'Python')
  if (!python) return
  const { language } = await python.load()
  for (const [, code] of blocks) {
    if (/\b(?:from|import)\s+selenium\b/u.test(code)) {
      const unknown = [...code.matchAll(/\bBy\.([A-Z][A-Z_0-9]+)\b/gu)]
        .map(match => match[1]).filter(name => !seleniumLocators.has(name))
      if (unknown.length) {
        return `В Selenium отсутствует: ${[...new Set(unknown)].map(name => 'By.' + name).join(', ')}. Используй By.ID для id или By.CSS_SELECTOR с готовой строкой css из снимка.`
      }
    }
    let error = -1
    language.parser.parse(code).iterate({ enter(node) {
      if (error === -1 && (node.type.isError || (node.name === 'AssertStatement' && code[node.to - 1] === ','))) error = node.from
    } })
    if (error >= 0) {
      const line = code.slice(0, error).split('\n').length
      return `В Python-коде синтаксическая ошибка около строки ${line}. Проверь кавычки вокруг селекторов и оставь сообщение assert на той же строке.`
    }
  }
}
