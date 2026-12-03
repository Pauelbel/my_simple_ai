import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'
import { test } from 'node:test'
const appRequire = createRequire(new URL('../apps/package.json', import.meta.url))
const { createServer: createVite } = await import(pathToFileURL(appRequire.resolve('vite')).href)
const { chromium } = appRequire('playwright-core')

test('dev-only Models settings discover, recover, restore after reload and delete the profile', async t => {
  let replies = 0
  const provider = createServer((request, response) => {
    response.setHeader('content-type', 'application/json')
    if (request.url === '/v1/models') return response.end('{"data":[{"id":"local-model"}]}')
    if (++replies === 1) { response.statusCode = 502; return response.end('{}') }
    response.end('{"choices":[{"message":{"content":"Готово"}}]}')
  })
  t.after(() => new Promise(resolve => provider.close(resolve)))
  await new Promise(resolve => provider.listen(0, '127.0.0.1', resolve))
  const vite = await createVite({ server: { port: 0 } })
  t.after(() => vite.close())
  await vite.listen()
  const origin = 'http://127.0.0.1:' + vite.httpServer.address().port
  const rejected = await fetch(origin + '/__msa-dev/models', {
    method: 'POST', headers: { origin: 'https://other.invalid', 'x-msa-dev': 'models', 'content-type': 'application/json' },
    body: JSON.stringify({ action: 'probe', server: 'http://127.0.0.1:' + provider.address().port, model: 'local-model' }),
  })
  assert.equal(rejected.status, 403)
  assert.equal(replies, 0)
  const browser = await chromium.launch({ channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  await page.route('https://raw.githubusercontent.com/**', route => route.abort())
  await page.goto(origin)
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  const models = nav.getByRole('button', { name: 'Модели (dev)', exact: true })
  const plugins = nav.getByRole('button', { name: 'Плагины', exact: true })
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  assert.equal(await models.count(), 0)
  await plugins.click()
  const previewCard = page.locator('.plugin-row').filter({ hasText: 'Модели (dev)' })
  await previewCard.getByRole('button', { name: 'Подключить', exact: true }).click()
  await models.click()
  const address = page.getByRole('textbox', { name: 'Адрес сервера' })
  await page.getByRole('button', { name: 'Пример Strata' }).click()
  assert.equal(await address.inputValue(), 'http://127.0.0.1:47831/v1')
  const host = 'http://127.0.0.1:' + provider.address().port
  await address.fill(host)
  await address.press('Tab')
  await page.getByRole('button', { name: 'Найти модели' }).click()
  await page.getByText('Модели найдены.', { exact: false }).waitFor()
  assert.equal(await address.inputValue(), host + '/v1')
  const probe = page.getByRole('button', { name: 'Проверить ответ' })
  await probe.click()
  await page.getByText('HTTP 502', { exact: false }).waitFor()
  await probe.click()
  await page.getByText('Модель ответила: Готово', { exact: true }).waitFor()
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await models.click()
  assert.equal(await address.inputValue(), host + '/v1')
  assert.equal(await page.getByRole('combobox', { name: 'Модель' }).inputValue(), 'local-model')
  await plugins.click()
  await previewCard.getByRole('button', { name: 'Удалить полностью' }).click()
  await page.getByRole('dialog', { name: 'Удалить плагин полностью?' }).getByRole('button', { name: 'Удалить', exact: true }).click()
  assert.equal(await page.evaluate(() => localStorage.getItem('my-simple-ai.models-preview.v1')), null)
  assert.equal(await models.count(), 0)
})