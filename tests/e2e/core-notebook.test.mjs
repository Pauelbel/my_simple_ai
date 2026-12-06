import assert from 'node:assert/strict'
import { before, after, test } from 'node:test'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'

const appRequire = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = appRequire('playwright-core')
const { preview } = await import(pathToFileURL(appRequire.resolve('vite')).href)

let server, browser, origin
before(async () => {
  server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  origin = 'http://127.0.0.1:' + server.httpServer.address().port
  browser = await chromium.launch({ channel: 'msedge' })
})
after(async () => {
  try { await browser?.close() } finally { await server?.close() }
})

test('offline notebook creates, searches and opens a note at 900px', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 }, offline: false })
  t.after(() => page.close())
  await page.route('**/*', route => route.request().url().startsWith(origin + '/') ? route.continue() : route.abort())
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto(origin)
  assert.equal(await page.title(), 'Simple Harness')
  const icon = await page.locator('link[rel="icon"]').evaluate(async link => {
    const image = new Image()
    image.src = link.href
    await image.decode()
    return [image.naturalWidth, image.naturalHeight]
  })
  assert.deepEqual(icon, [512, 512])
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  await page.getByRole('textbox', { name: 'Имя заметки' }).fill('Проверка ядра')
  await page.getByRole('textbox', { name: 'Имя заметки' }).press('Enter')
  await page.getByRole('heading', { name: 'Проверка ядра', level: 2 }).waitFor()
  await page.getByRole('button', { name: 'Поиск заметок', exact: true }).click()
  const search = page.getByRole('textbox', { name: 'Поиск заметок' })
  await search.fill('ядра')
  assert.equal(await page.locator('.note-card').count(), 1)
  await search.press('Escape')
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Поиск заметок')
  const buttons = await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button').all()
  assert.deepEqual(await Promise.all(buttons.map(b => b.getAttribute('aria-label'))), ['Заметки', 'Настройки'])
  await page.getByRole('button', { name: 'Настройки' }).click()
  const theme = page.getByRole('switch', { name: 'Тёмная тема' })
  await theme.click()
  assert.equal(await theme.getAttribute('aria-checked'), 'false')
  await page.reload()
  await page.getByRole('button', { name: 'Настройки' }).click()
  assert.equal(await theme.getAttribute('aria-checked'), 'false')
  assert.equal(await page.getByRole('navigation', { name: 'Разделы настроек' }).getByRole('button').count(), 3)
  assert.deepEqual(errors, [])
})


test('long folder titles stay inside the notebook list at minimum width', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  const name = '1'.repeat(75)
  await page.getByRole('button', { name: 'Новая папка' }).click()
  const input = page.getByRole('textbox', { name: 'Имя папки' })
  await input.fill(name)
  await input.press('Enter')
  await page.getByRole('button', { name, exact: true }).click()
  const heading = page.locator('.library-panel .panel-heading')
  await heading.getByText('Заметки', { exact: true }).waitFor()
  const layout = await heading.evaluate(header => {
    const title = document.querySelector('.folder-select[aria-current] span')
    const count = header.querySelector('span')
    return {
      truncated: title.scrollWidth > title.clientWidth,
      countFits: count.getBoundingClientRect().right <= header.getBoundingClientRect().right,
    }
  })
  assert.equal(layout.countFits, true, 'the note count must stay inside the list header')
  assert.equal(layout.truncated, true, 'the long title must be clipped, not expand the column')
  assert.equal(await page.getByRole('button', { name, exact: true }).getAttribute('title'), name)
})

test('notebook commits names on blur and exposes rename and delete from the context menu', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('button', { name: 'Новая папка' }).click()
  const folderInput = page.getByRole('textbox', { name: 'Имя папки' })
  await folderInput.fill('Пробная папка')
  await page.locator('.topbar h1').click()
  const folder = page.getByRole('button', { name: 'Пробная папка', exact: true })
  await folder.waitFor()
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  await page.getByRole('textbox', { name: 'Имя заметки' }).fill('Старое имя')
  await page.locator('.topbar h1').click()
  await page.getByRole('heading', { name: 'Старое имя', level: 2 }).waitFor()
  await page.getByRole('button', { name: 'Старое имя', exact: true }).dblclick()
  const title = page.getByRole('textbox', { name: 'Новое имя заметки' })
  await title.fill('Новое имя')
  await title.press('Enter')
  const note = page.getByRole('button', { name: 'Новое имя', exact: true })
  await note.waitFor()
  await note.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Удалить' }).click()
  await page.getByRole('dialog', { name: 'Удалить заметку?' }).getByRole('button', { name: 'Отмена' }).click()
  await note.waitFor()
  await folder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Редактировать' }).click()
  const newFolder = page.getByRole('textbox', { name: 'Новое имя папки' })
  await newFolder.fill('Переименованная папка')
  await page.locator('.topbar h1').click()
  await note.waitFor()
  const renamedFolder = page.getByRole('button', { name: 'Переименованная папка', exact: true })
  await renamedFolder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Удалить' }).click()
  await page.getByRole('dialog', { name: 'Удалить папку?' }).getByRole('button', { name: 'Удалить', exact: true }).click()
  await renamedFolder.waitFor({ state: 'detached' })
  await note.waitFor({ state: 'detached' })
})

test('pins belong to their own folders or notes and only pinned rows show a pushpin', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  const folder = page.getByRole('button', { name: 'Идеи', exact: true })
  const note = page.getByRole('button', { name: 'Интерфейс', exact: true })
  await note.waitFor()
  assert.equal(await page.locator('.list-pin, .pin-indicator').count(), 0)
  await folder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Закрепить', exact: true }).click()
  assert.equal(await page.locator('.folder-select').first().innerText(), 'Идеи')
  await note.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Закрепить', exact: true }).click()
  assert.equal(await page.locator('.note-card').first().innerText(), 'Интерфейс')
  assert.equal(await page.locator('.pin-indicator').count(), 2)
  await page.reload()
  await page.locator('.pin-indicator').first().waitFor()
  assert.equal(await page.locator('.pin-indicator').count(), 2)
  for (const entry of [folder, note]) {
    await entry.click({ button: 'right' })
    await page.getByRole('menuitem', { name: 'Открепить', exact: true }).click()
  }
  assert.equal(await page.locator('.pin-indicator').count(), 0)
})

test('three settings tabs separate storage, appearance and plugins in both themes', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  assert.deepEqual(await nav.getByRole('button').allTextContents(), ['Общие', 'Заметки', 'Плагины'])
  const font = page.getByLabel('Шрифт интерфейса')
  assert.equal(await font.inputValue(), 'system')
  for (const [id, family] of [['tahoma', 'Tahoma'], ['trebuchet', 'Trebuchet MS'], ['georgia', 'Georgia'], ['consolas', 'Consolas']]) {
    await font.selectOption(id)
    assert.equal(await page.locator('.app-frame').getAttribute('data-interface-font'), id)
    assert.ok((await page.locator('.font-preview').evaluate(el => getComputedStyle(el).fontFamily)).includes(family))
    assert.ok((await page.getByRole('navigation', { name: 'Разделы настроек' }).evaluate(el => getComputedStyle(el).fontFamily)).includes(family))
  }
  await page.getByRole('switch', { name: 'Тёмная тема' }).click()
  assert.match(await page.locator('.app-frame').getAttribute('class'), /light/)
  assert.equal(await page.locator('.app-frame').getAttribute('data-interface-font'), 'consolas')
  await nav.getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByText('Папка заметок', { exact: true }).waitFor()
  assert.equal(await font.count(), 0)
  await nav.getByRole('button', { name: 'Плагины' }).click()
  await page.getByRole('heading', { name: 'Каталог плагинов' }).waitFor()
  assert.equal(await page.getByText('Папка заметок', { exact: true }).count(), 0)
  assert.equal(await page.locator('.workspace').evaluate(el => el.scrollWidth <= el.clientWidth), true)
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  assert.equal(await font.inputValue(), 'consolas')
  assert.match(await page.locator('.app-frame').getAttribute('class'), /light/)
})

test('old local modules cannot restore removed navigation items', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.addInitScript(() => {
    localStorage.setItem('my-simple-ai.module-registry.v1', JSON.stringify([{
      installed: true, value:true, version:'0.1.0', manifest:{
        schemaVersion:1, id:'autotests-preview', label:'Автотесты', description:'Сохранённый модуль',
        setting:{label:'Пример', default:true}
      }
    }]))
  })
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await page.getByRole('button', { name: 'Плагины', exact: true }).click()
  await page.getByRole('heading', { name: 'Каталог плагинов' }).waitFor()
  assert.equal(await page.getByText(/Автотесты|Тестовый модуль/).count(), 0)
  assert.ok(await page.evaluate(() => localStorage.getItem('my-simple-ai.module-registry.v1').includes('autotests-preview')))
})
