type Explanation = { reason: string; next: string }
type Diagnostic = string | null | undefined

const showDetails = 'Откройте «Технические детали ошибки», чтобы увидеть исходное сообщение.'

function compactValue(value: string) {
  const clean = value.trim().replace(/^(['"])(.*)\1$/u, '$2')
  return clean.length > 100 ? clean.slice(0, 100) + '…' : clean
}

export function explainQaFailure(status: string, diagnostics: readonly Diagnostic[]): Explanation {
  if (status === 'not_run') return {
    reason: 'Тест не был выполнен.',
    next: 'Проверьте журнал запуска и запустите тест ещё раз после устранения ошибки.',
  }
  // Inspect the test and its steps together: pytest can wrap a locator error in an assertion.
  const messages = diagnostics.filter((entry): entry is string => Boolean(entry?.trim()))
  const raw = messages.map(entry => entry.slice(0, 32_000)).join('\n')
  const count = raw.match(/strict mode violation:[^\r\n]*?\b(?:resolved to|matched)\s+(\d+)\s+elements?/iu)?.[1]
  if (/strict mode violation/iu.test(raw)) return {
    reason: 'По локатору найдено несколько элементов вместо одного.' + (count ? ' Найдено элементов: ' + count + '.' : ''),
    next: 'Проверьте, что открылась нужная страница, и уточните локатор: он должен находить ровно один элемент.',
  }
  if (/net::ERR_[A-Z_]+|ERR_CONNECTION_|ERR_NAME_NOT_RESOLVED|ERR_INTERNET_DISCONNECTED/iu.test(raw)) return {
    reason: 'Браузер не смог открыть страницу из-за сетевой ошибки.',
    next: 'Проверьте адрес, соединение и доступность сайта, затем повторите запуск.',
  }
  if (/target page, context or browser has been closed|browser (?:has been|was) closed/iu.test(raw)) return {
    reason: 'Страница или браузер закрылись до завершения теста.',
    next: 'Проверьте шаги перед ошибкой и условия запуска браузера.',
  }
  if (/\belement\(s\) not found\b|\bno elements? (?:found|matched)\b/iu.test(raw)) return {
    reason: 'Элемент не найден на странице.',
    next: 'Проверьте предыдущий шаг, дождитесь загрузки нужного экрана и убедитесь, что локатор ещё актуален.',
  }
  if (/expected to be visible[^\r\n]*[\r\n]+[ \t]*Actual value:\s*hidden\b/iu.test(raw)) return {
    reason: 'Элемент найден, но скрыт.',
    next: 'Проверьте, при каком действии или условии элемент должен появиться.',
  }
  if (/expected to be (?:enabled|editable)[^\r\n]*[\r\n]+[ \t]*Actual value:\s*(?:disabled|readonly)\b/iu.test(raw)) return {
    reason: 'Элемент найден, но недоступен для действия.',
    next: 'Проверьте, выполнены ли условия, при которых элемент становится доступным.',
  }
  const text = raw.match(/expected to (have|contain) text(?:\s+|:\s*)['"]([^'"\r\n]+)['"]/iu)
  if (text) {
    const actual = raw.slice((text.index ?? 0) + text[0].length).match(/^[ \t]*\r?\n[ \t]*(?:Actual value|Received text):[ \t]*([^\r\n]+)/iu)?.[1]
    if (actual && !/^(?:None|null|undefined|<element\(s\) not found>)$/iu.test(actual.trim())) return {
      reason: (text[1].toLowerCase() === 'contain' ? 'В тексте не найден ожидаемый фрагмент.' : 'Текст элемента не совпал.')
        + ' Ожидалось: «' + compactValue(text[2]) + '». Получено: «' + compactValue(actual) + '».',
      next: 'Сверьте текст на странице и ожидаемое значение в проверке.',
    }
  }
  if (/TimeoutError|\btimeout\b[^\r\n]*\bexceeded\b|\btimed out\b/iu.test(raw)) {
    const milliseconds = Number(raw.match(/\btimeout(?:\s+of)?\s+(\d+)\s*ms\b/iu)?.[1])
    const waited = milliseconds > 0 && Number.isFinite(milliseconds)
      ? ' за ' + (milliseconds / 1000).toLocaleString('ru', { maximumFractionDigits: 3 }) + ' с' : ' за отведённое время'
    const loading = /(?:Page\.goto|waiting for navigation|page\.wait_for_load_state)/iu.test(raw)
    return {
      reason: loading ? 'Страница не загрузилась' + waited + '.' : 'Действие или проверка не завершились' + waited + '.',
      next: loading ? 'Проверьте, открывается ли адрес и хватает ли времени на загрузку (Настройки → Автотесты).'
        : 'Проверьте, открылась ли нужная страница и появился ли элемент. Если страница просто медленная, проверьте таймаут в настройках.',
    }
  }
  if (text) return {
    reason: 'Не удалось подтвердить ожидаемый текст: «' + compactValue(text[2]) + '».',
    next: 'Проверьте, какой элемент найден и какой текст показан на странице.',
  }
  const plain = messages.map(message => message.trim()).find(message =>
    message.length <= 160 && /[а-яё]/iu.test(message) && !/[\r\n<>{}]/u.test(message)
      && !/(?:AssertionError|Error:|Traceback|Call log|File ["'])/iu.test(message))
  if (plain) return { reason: plain, next: 'Проверьте шаг, на котором остановился тест. ' + showDetails }
  if (/\bAssertionError\b|\bassert\b/iu.test(raw)) return {
    reason: 'Одна из проверок теста не прошла.',
    next: 'Сверьте ожидаемый результат с тем, что показала страница. ' + showDetails,
  }
  return {
    reason: status === 'broken' ? 'Техническая ошибка помешала выполнить тест.' : 'Причину падения не удалось определить автоматически.',
    next: messages.length ? showDetails : 'Откройте журнал запуска или отчёт Allure, если он доступен.',
  }
}

export function uniqueQaDiagnostics(entries: readonly Diagnostic[]) {
  const normalize = (value: string) => value.replace(/\r\n/g, '\n').trim()
  const diagnostics: { original: string; normalized: string }[] = []
  for (const original of entries) {
    if (!original?.trim()) continue
    const normalized = normalize(original)
    if (diagnostics.some(item => item.normalized.includes(normalized))) continue
    for (let i = diagnostics.length - 1; i >= 0; i--) {
      if (normalized.includes(diagnostics[i].normalized)) diagnostics.splice(i, 1)
    }
    diagnostics.push({ original: original.trim(), normalized })
  }
  return diagnostics.map(item => item.original)
}
