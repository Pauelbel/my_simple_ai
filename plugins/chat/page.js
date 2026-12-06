function panelPage(request) {
  if (location.href !== request.url) return { error: 'Страница изменилась. Повторите запрос.' }

  const clean = value => value.replace(/\s+/gu, ' ').trim()
  const buttonSelector = 'button, [role="button"], input[type="button"], input[type="submit"], input[type="reset"]'
  const excludedText = 'input, textarea, select, [contenteditable], script, style, template, noscript'
  const rendered = element => element.checkVisibility({
    opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true,
  })

  function onScreen(rect, element, hitTest) {
    const left = Math.max(0, rect.left)
    const top = Math.max(0, rect.top)
    const right = Math.min(document.documentElement.clientWidth, rect.right)
    const bottom = Math.min(document.documentElement.clientHeight, rect.bottom)
    if (left >= right || top >= bottom) return false
    if (!hitTest) return true
    const hit = document.elementFromPoint((left + right) / 2, (top + bottom) / 2)
    return hit !== null && element.contains(hit)
  }

  const labelOf = element => {
    if (element instanceof HTMLInputElement) return clean(element.value)
    return clean(element.innerText) || clean(element.getAttribute('aria-label') || element.title || '')
  }
  const eligible = element => !element.matches(':disabled')
    && !element.closest('[inert], [aria-disabled="true"]')

  const selectors = {
    button: buttonSelector,
    link: 'a[href], [role="link"]',
    control: buttonSelector + ', a[href], [role="link"]',
    field: 'textarea, input:not([type]), input[type="text"], input[type="search"], input[type="email"], input[type="url"], input[type="tel"], input[type="number"]',
    select: 'select',
    text: 'h1,h2,h3,h4,h5,h6,p,li,dt,dd,td,th,figcaption,[role="heading"],[role="paragraph"]',
  }
  const visible = element => element instanceof HTMLElement && rendered(element)
    && Array.from(element.getClientRects()).some(rect => onScreen(rect, element, true))
  const references = globalThis.mySimpleAiReferences ??= { url: '', prefix: '', elements: new Map() }

  function snapshot(preferred = []) {
    const text = []
    let size = 0
    let checked = 0
    if (request.includeText !== false && document.body) {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
      const range = document.createRange()
      for (let node = walker.nextNode(); node && size < 2400 && checked < 3000; node = walker.nextNode()) {
        checked++
        const parent = node.parentElement
        if (!node.data.trim() || !parent || parent.closest(excludedText)) continue
        if (!rendered(parent) && getComputedStyle(parent).display !== 'contents') continue
        range.selectNodeContents(node)
        if (!Array.from(range.getClientRects()).some(rect => onScreen(rect, parent, false))) continue
        const words = []
        for (const word of node.data.matchAll(/\S+/gu)) {
          if (checked++ >= 3000 || size >= 2400) break
          range.setStart(node, word.index)
          range.setEnd(node, word.index + word[0].length)
          if (Array.from(range.getClientRects()).some(rect => onScreen(rect, parent, true))) {
            const visible = word[0].slice(0, 2400 - size)
            words.push(visible)
            size += visible.length + 1
          }
        }
        if (words.length) text.push(words.join(' '))
      }
    }
    const address = new URL(location.href)
    const interactive = ['field', 'select', 'button', 'link']
    const roles = [...interactive, 'text']
    const candidates = new Set(preferred.slice(0, 12))
    for (const role of request.includeText === false ? interactive : roles) {
      const limit = role === 'text' ? 5 : 10
      let found = 0
      for (const element of document.querySelectorAll(selectors[role])) {
        if (visible(element)) {
          candidates.add(element)
          if (++found >= limit) break
        }
      }
    }
    references.url = location.href
    references.prefix = crypto.getRandomValues(new Uint32Array(2)).join('e')
    references.elements.clear()
    const elements = [...candidates].slice(0, 36).map((element, index) => {
      const role = roles.find(kind => element.matches(selectors[kind]))
      const label = nameOf(element).slice(0, 140)
      const id = references.prefix + 'e' + (index + 1)
      references.elements.set(id, { element, role, label, href: element.getAttribute('href') })
      const area = element.closest('form, search, nav, [role="search"], [role="navigation"], section, [role="region"]')
      const group = area && (area.getAttribute('aria-label') || area.querySelector(':scope > h1, :scope > h2, :scope > legend')?.textContent || area.getAttribute('role') || area.localName)
      const testId = element.getAttribute('data-testid')
      const name = element.getAttribute('name')
      const htmlId = element.id
      const href = element instanceof HTMLAnchorElement && URL.canParse(element.href, location.href)
        ? new URL(element.href, location.href) : null
      const summary = { id, role, label }
      if (group) summary.group = clean(group).slice(0, 70)
      if (htmlId) summary.htmlId = htmlId.slice(0, 90)
      if (testId) summary.testId = testId.slice(0, 90)
      if (name) summary.name = name.slice(0, 90)
      if (testId && testId.length <= 90) summary.css = `[data-testid=${CSS.escape(testId)}]`
      else if (htmlId && htmlId.length <= 90) summary.css = `#${CSS.escape(htmlId)}`
      else if (name && name.length <= 90) summary.css = `[name=${CSS.escape(name)}]`
      if (href && /^https?:$/u.test(href.protocol)) summary.href = (href.origin === address.origin ? '' : href.origin) + href.pathname.slice(0, 120)
      if (!eligible(element)) summary.disabled = true
      if (element instanceof HTMLInputElement) summary.type = element.type
      if (element instanceof HTMLSelectElement) {
        summary.options = Array.from(element.options).filter(option => !option.disabled && !option.closest('optgroup[disabled]'))
          .slice(0, 8).map(option => clean(option.label).slice(0, 60))
        summary.selected = clean(element.selectedOptions[0]?.label ?? '').slice(0, 60)
      }
      return summary
    })
    return {
      url: address.origin + address.pathname,
      title: clean(document.title).slice(0, 240),
      text: text.join('\n'),
      elements,
    }
  }

  const action = request.ui
  if (!action) return { snapshot: snapshot() }

  const marked = globalThis.mySimpleAiHighlights ??= new Map()
  const styles = [
    ['outline-color', 'rgb(255, 216, 70)'],
    ['outline-style', 'solid'],
    ['outline-width', '3px'],
  ]

  function clear() {
    let count = 0
    for (const [element, originals] of marked) {
      if (element.isConnected) count++
      for (const [name, value, priority, applied] of originals) {
        if (element.style.getPropertyValue(name) !== applied || element.style.getPropertyPriority(name) !== 'important') continue
        if (value) element.style.setProperty(name, value, priority)
        else element.style.removeProperty(name)
      }
    }
    marked.clear()
    return count
  }

  const beforeUrl = new URL(location.href).origin + new URL(location.href).pathname
  if (action.kind !== 'find' && (Date.now() >= request.expiresAt || location.href !== request.url)) {
    return { error: 'Страница изменилась или истекло время команды. Повторите запрос.' }
  }
  if (action.kind === 'clear') return { count: clear(), before_url: beforeUrl }
  if (action.kind === 'scroll') {
    const top = action.direction === 'top' ? -document.documentElement.scrollHeight
      : action.direction === 'bottom' ? document.documentElement.scrollHeight
      : Math.round(window.innerHeight * 0.8) * (action.direction === 'up' ? -1 : 1)
    const before = window.scrollY
    window.scrollBy({ top, behavior: 'instant' })
    return { count: Number(window.scrollY !== before), before_url: beforeUrl }
  }

  const selector = selectors[action.target.role]
  if (!selector) return { error: 'Уточните тип элемента.' }

  function nameOf(element) {
    const ariaRefs = element.getAttribute('aria-labelledby')?.trim().split(/\s+/u) ?? []
    const referenced = clean(ariaRefs.map(id => document.getElementById(id)?.textContent ?? '').join(' '))
    const ariaLabel = clean(element.getAttribute('aria-label') ?? '')
    const linked = clean(Array.from(element.labels ?? [], label => {
      const copy = label.cloneNode(true)
      copy.querySelectorAll('input, textarea, select, button').forEach(control => control.remove())
      return copy.textContent ?? ''
    }).join(' '))
    if (referenced || ariaLabel || linked) return referenced || ariaLabel || linked
    if (element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) {
      return element.matches(buttonSelector) ? labelOf(element)
        : clean(element.placeholder || element.title || element.name || '')
    }
    return labelOf(element)
  }

  const requested = clean(action.target.label ?? '').toLocaleLowerCase()
  const singular = ['click', 'fill', 'select'].includes(action.kind)
  const id = action.target.id
  if (singular && !requested && !id) return { error: 'Уточните подпись элемента.' }
  const reference = id && references.url === location.href && references.elements.get(id)
  if (id && (!reference || reference.role !== action.target.role || !reference.element.isConnected
      || !reference.element.matches(selector) || !visible(reference.element)
      || reference.element.getAttribute('href') !== reference.href
      || nameOf(reference.element).slice(0, 140) !== reference.label)) {
    return { error: 'Цель устарела. Снимите актуальное состояние страницы.' }
  }
  const candidates = reference ? [reference.element] : Array.from(document.querySelectorAll(selector)).filter(visible)
  const locator = action.target.locator
  const attributes = { htmlId: 'id', testId: 'data-testid', name: 'name' }
  const matches = candidates.filter(element => {
    if (locator) return element.getAttribute(attributes[locator.by]) === locator.value
    if (!requested) return true
    const name = nameOf(element).toLocaleLowerCase()
    return action.kind === 'find' || (action.kind === 'highlight' && action.target.role === 'text')
      ? name.includes(requested) : name === requested
  })
  if (!matches.length && action.kind !== 'find') return { error: 'В видимой области нет подходящего элемента.' }
  if ((singular || (action.kind === 'highlight' && requested)) && matches.length !== 1) {
    return { error: 'В видимой области найдено несколько подходящих элементов. Уточните подпись или прокрутите страницу.' }
  }
  const names = matches.map(nameOf).filter(Boolean).slice(0, 12)
  if (action.kind === 'find') return { count: matches.length, names, snapshot: snapshot(matches) }
  if (action.kind === 'highlight') {
    clear()
    for (const element of matches) {
      const originals = styles.map(([name, applied]) => {
        const prior = [name, element.style.getPropertyValue(name), element.style.getPropertyPriority(name), applied]
        element.style.setProperty(name, applied, 'important')
        return prior
      })
      marked.set(element, originals)
    }
    return { count: marked.size, names, before_url: beforeUrl }
  }

  const element = matches[0]
  if (!element.isConnected || !eligible(element)) return { error: 'Элемент недоступен для действия.' }
  if (action.kind === 'click' && ['button', 'link', 'control'].includes(action.target.role)) {
    HTMLElement.prototype.click.call(element)
  } else if (action.kind === 'fill' && action.target.role === 'field'
      && (element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement)) {
    const autoComplete = element.getAttribute('autocomplete') ?? ''
    if (element.readOnly || /\b(?:one-time-code|current-password|new-password|cc-[\w-]+)\b/iu.test(autoComplete)) {
      return { error: 'Это поле защищено или доступно только для чтения.' }
    }
    if (element.maxLength >= 0 && action.value.length > element.maxLength) {
      return { error: 'Текст превышает допустимую длину поля.' }
    }
    const prototype = element instanceof HTMLInputElement ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype
    if (element instanceof HTMLInputElement && element.type === 'number' && action.value && !Number.isFinite(Number(action.value))) {
      return { error: 'Для этого поля требуется число.' }
    }
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(element, action.value)
    element.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' }))
    element.dispatchEvent(new Event('change', { bubbles: true }))
    const expected = element instanceof HTMLTextAreaElement ? action.value.replace(/\r\n?/gu, '\n')
      : element.type === 'email' || element.type === 'url' ? action.value.replace(/[\r\n]/gu, '').trim()
      : action.value.replace(/[\r\n]/gu, '')
    if (!element.isConnected || element.value !== expected) {
      return { error: 'Страница не сохранила введённое значение. Проверьте поле.' }
    }
  } else if (action.kind === 'select' && action.target.role === 'select' && element instanceof HTMLSelectElement) {
    const wanted = clean(action.value).toLocaleLowerCase()
    const options = Array.from(element.options).filter(option =>
      !option.disabled && !option.closest('optgroup[disabled]') && clean(option.label).toLocaleLowerCase() === wanted)
    if (options.length !== 1) return { error: options.length ? 'Найдено несколько вариантов с такой подписью.' : 'В списке нет такого варианта.' }
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'selectedIndex').set.call(element, options[0].index)
    element.dispatchEvent(new Event('input', { bubbles: true }))
    element.dispatchEvent(new Event('change', { bubbles: true }))
    if (!element.isConnected || element.selectedOptions[0] !== options[0]) {
      return { error: 'Страница не сохранила выбранный вариант. Проверьте список.' }
    }
  } else {
    return { error: 'Этот элемент не поддерживает указанное действие.' }
  }
  return { count: 1, names, before_url: beforeUrl }
}
