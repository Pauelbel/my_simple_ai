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

  const buttons = Array.from(document.querySelectorAll(buttonSelector)).filter(element =>
    element instanceof HTMLElement && rendered(element)
    && Array.from(element.getClientRects()).some(rect => onScreen(rect, element, true)))
  const labelOf = element => {
    if (element instanceof HTMLInputElement) return clean(element.value)
    return clean(element.innerText) || clean(element.getAttribute('aria-label') || element.title || '')
  }
  const eligible = element => !element.matches(':disabled')
    && !element.closest('[inert], [aria-disabled="true"]')

  function snapshot() {
    const text = []
    let size = 0
    let checked = 0
    if (document.body) {
      const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
      const range = document.createRange()
      for (let node = walker.nextNode(); node && size < 4800 && checked < 3000; node = walker.nextNode()) {
        checked++
        const parent = node.parentElement
        if (!node.data.trim() || !parent || parent.closest(excludedText)) continue
        if (!rendered(parent) && getComputedStyle(parent).display !== 'contents') continue
        range.selectNodeContents(node)
        if (!Array.from(range.getClientRects()).some(rect => onScreen(rect, parent, false))) continue
        const words = []
        for (const word of node.data.matchAll(/\S+/gu)) {
          if (checked++ >= 3000 || size >= 4800) break
          range.setStart(node, word.index)
          range.setEnd(node, word.index + word[0].length)
          if (Array.from(range.getClientRects()).some(rect => onScreen(rect, parent, true))) {
            const visible = word[0].slice(0, 4800 - size)
            words.push(visible)
            size += visible.length + 1
          }
        }
        if (words.length) text.push(words.join(' '))
      }
    }
    const address = new URL(location.href)
    return {
      url: address.origin + address.pathname,
      title: clean(document.title).slice(0, 240),
      text: text.join('\n'),
      buttons: buttons.map(labelOf).filter(label => label && label.length <= 200).slice(0, 40),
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

  const selectors = {
    button: buttonSelector,
    link: 'a[href], [role="link"]',
    control: buttonSelector + ', a[href], [role="link"]',
    field: 'textarea, input:not([type]), input[type="text"], input[type="search"], input[type="email"], input[type="url"], input[type="tel"], input[type="number"]',
    select: 'select',
    text: 'h1,h2,h3,h4,h5,h6,p,li,dt,dd,td,th,figcaption,[role="heading"],[role="paragraph"]',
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
  if (singular && !requested) return { error: 'Уточните подпись элемента.' }
  const candidates = action.target.role === 'button' ? buttons : Array.from(document.querySelectorAll(selector))
    .filter(element => element instanceof HTMLElement && rendered(element)
      && Array.from(element.getClientRects()).some(rect => onScreen(rect, element, true)))
  const matches = candidates.filter(element => {
    if (!requested) return true
    const name = nameOf(element).toLocaleLowerCase()
    return action.kind === 'find' || (action.kind === 'highlight' && action.target.role === 'text')
      ? name.includes(requested) : name === requested
  })
  if (!matches.length) return { error: 'В видимой области нет подходящего элемента.' }
  if ((singular || (action.kind === 'highlight' && requested)) && matches.length !== 1) {
    return { error: 'В видимой области найдено несколько подходящих элементов. Уточните подпись или прокрутите страницу.' }
  }
  const names = matches.map(nameOf).filter(Boolean).slice(0, 12)
  if (action.kind === 'find') return { count: matches.length, names, snapshot: snapshot() }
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
