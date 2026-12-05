import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { createServer } from 'node:http'
import { readFile } from 'node:fs/promises'
import { createRequire } from 'node:module'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
let server, browser, origin
const packages = new Map()

before(async () => {
  for (const id of ['models', 'chat', 'memory', 'autotests']) {
    const pkg = JSON.parse(await readFile(new URL('../../plugins/' + id + '/package.json', import.meta.url), 'utf8'))
    assert.equal(pkg.id, id)
    if (id === 'autotests') assert.ok(pkg.files['runner.py'])
    else assert.deepEqual(pkg.files, {})
    packages.set(id, pkg)
  }
  server = createServer((req, res) => {
    if (req.url === '/favicon.ico') return res.writeHead(204).end()
    const [, id, asset] = req.url.split('/')
    if (!id) return res.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>Test host</title>')
    const pkg = packages.get(id)
    if (!pkg) return res.writeHead(404).end()
    if (asset === 'plugin.js') return res.writeHead(200, { 'content-type': 'application/javascript' }).end(pkg.script)
    if (asset === 'plugin.css') return res.writeHead(200, { 'content-type': 'text/css' }).end(pkg.style)
    res.writeHead(200, { 'content-type': 'text/html;charset=utf-8', 'content-security-policy':
      "default-src 'none'; form-action 'none'; sandbox allow-scripts allow-forms; script-src " + origin + "; style-src " + origin })
      .end('<!doctype html><html lang="ru"><link rel="stylesheet" href="plugin.css"><script defer src="plugin.js"></script><body><div id="app"></div></body></html>')
  })
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  origin = 'http://127.0.0.1:' + server.address().port
  browser = await chromium.launch({ channel: 'msedge' })
})
after(async () => { await browser?.close(); if (server) await new Promise(resolve => server.close(resolve)) })

async function open(t, id, options = {}) {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  page.setDefaultTimeout(8000)
  page.on('pageerror', error => t.diagnostic(error.message))
  page.on('console', message => { if (message.type() === 'error') t.diagnostic(message.text()) })
  t.after(() => page.close())
  await page.goto(origin)
  await page.evaluate(({ id, options }) => {
    const frame = document.createElement('iframe')
    frame.sandbox = 'allow-scripts allow-forms'
    frame.title = id
    frame.width = '680'
    frame.height = '490'
    window.calls = []
    window.addEventListener('message', event => {
      if (event.source !== frame.contentWindow || event.data.type !== 'msa-ready') return
      const {port1, port2} = new MessageChannel()
      window.port = port1
      port1.onmessage = ({ data }) => {
        window.calls.push(data)
        if (data.serviceResult) return
        let value
        switch (data.action) {
          case 'save':
            if (window.failSave) {
              port1.postMessage({seq:data.seq,ok:false,error:'Хранилище заполнено.'})
              return
            }
            window.saved = data.data
            break
          case 'model-list': value = ['local-model']; break
          case 'model-probe':
          case 'model-reply': value = 'Готово'; break
          case 'qa-demo':
          case 'qa-project': value = {ok: true, tests: [{name:'test_hello',status:'passed'}], message:'Готово'}; break
          default: throw Error('Unexpected request: ' + data.action)
        }
        port1.postMessage({seq:data.seq,ok:true,value})
      }
      event.source.postMessage({type:'msa-init', id, dark: true, stored:null, modelEnabled:true, memoryEnabled:false,
        modelProfile:{server:'http://127.0.0.1:11434',model:'local-model'}, ...options}, '*', [port2])
    })
    frame.src = '/' + id + '/index.html'
    document.body.append(frame)
  }, { id, options })
  return {page, frame:page.frameLocator('iframe')}
}

test('Models validates the address, discovers a model and checks its response', async t => {
  const {page,frame} = await open(t,'models')
  const address = frame.getByRole('textbox',{name:'Адрес сервера'})
  await address.fill('https://example.com')
  await page.waitForFunction(() => window.saved && JSON.parse(window.saved).server === 'https://example.com')
  await frame.getByRole('button',{name:'Найти модели'}).click()
  await frame.getByRole('alert').filter({ hasText: /локальный/ }).waitFor()
  await frame.getByRole('button',{name:'Пример Ollama'}).click()
  await page.waitForFunction(() => window.saved && JSON.parse(window.saved).server === 'http://127.0.0.1:11434/v1')
  await frame.getByRole('button',{name:'Найти модели'}).click()
  await frame.getByRole('button',{name:'Проверить ответ'}).click()
  await frame.getByText('Модель ответила: Готово').waitFor()
  assert.equal(await page.evaluate(() => JSON.parse(window.saved).model),'local-model')
})

test('Chat persists a draft without Models and sends it when reopened with a model', async t => {
  const first = await open(t,'chat',{modelEnabled:false})
  await first.frame.getByRole('button',{name:'Новый диалог'}).click()
  await first.frame.getByRole('textbox',{name:'Сообщение'}).fill('Привет')
  assert.ok(await first.frame.getByRole('button',{name:'Отправить'}).isDisabled())
  await first.page.waitForFunction(() => window.saved?.includes('Привет'))
  const {page,frame} = await open(t,'chat',{stored:await first.page.evaluate(() => window.saved)})
  await frame.getByRole('button',{name:'Отправить'}).click()
  await frame.getByText('Готово',{exact:true}).waitFor()
  assert.equal(await page.evaluate(() => window.calls.find(item => item.action === 'model-reply').data.messages.at(-1).content),'Привет')
})

test('Memory persists a fact and answers context requests in light and dark themes', async t => {
  const {page,frame} = await open(t,'memory')
  await frame.getByRole('textbox',{name:'Факт'}).fill('Предпочитаю короткие ответы')
  await frame.getByRole('button',{name:'Сохранить факт'}).click()
  await frame.getByText('Факт сохранён.').waitFor()
  await page.evaluate(() => window.port.postMessage({service:'context',seq:50,prompt:'Что ты помнишь про меня?'}))
  await page.waitForFunction(() => window.calls.some(item => item.serviceResult === 50 && item.value.includes('Предпочитаю')))
  const body = frame.locator('body')
  const dark = await body.evaluate(el => getComputedStyle(el).color)
  await page.evaluate(() => window.port.postMessage({type:'msa-theme',dark:false}))
  await frame.locator('.light').waitFor()
  assert.notEqual(await body.evaluate(el => getComputedStyle(el).color),dark)
  assert.ok(await body.evaluate(el => el.scrollWidth <= el.clientWidth))
})

test('Autotests exposes both the local fixture and the native scenario picker', async t => {
  const {page,frame} = await open(t,'autotests')
  await frame.getByRole('button',{name:'Проверить автотесты'}).click()
  await frame.getByText('Демотест прошёл.').waitFor()
  await frame.getByRole('button',{name:'Выбрать сценарии'}).click()
  await page.waitForFunction(() => window.calls.some(item => item.action === 'qa-project'))
  await frame.getByText('test_hello: пройден').last().waitFor()
})

test('a failed Memory write shows an error and keeps the previous fact', async t => {
  const { page, frame } = await open(t,'memory')
  await frame.getByRole('textbox',{name:'Факт'}).fill('Я предпочитаю короткие ответы')
  await frame.getByRole('button',{name:'Сохранить факт'}).click()
  await frame.getByText('Факт сохранён.').waitFor()
  const previous = await page.evaluate(() => { window.failSave = true; return window.saved })
  await frame.getByRole('button',{name:'Изменить'}).click()
  await frame.getByRole('textbox',{name:'Факт'}).fill('Я предпочитаю подробные ответы')
  await frame.getByRole('button',{name:'Сохранить факт'}).click()
  await frame.getByRole('alert').filter({hasText:'Хранилище заполнено'}).waitFor()
  assert.equal(await page.evaluate(() => window.saved), previous)
  await frame.getByText('Я предпочитаю короткие ответы',{exact:true}).waitFor()
})

test('each package fits the minimum app viewport in both themes and stays isolated', async t => {
  for (const id of packages.keys()) {
    const { page, frame } = await open(t,id)
    await frame.getByRole('heading').first().waitFor()
    const metrics = () => frame.locator('body').evaluate(body => ({
      fits:body.scrollWidth <= body.clientWidth && body.querySelector('main').getBoundingClientRect().top < 80,
      background:getComputedStyle(document.documentElement).backgroundColor,
      opaque:self.origin === 'null',
    }))
    const dark = await metrics()
    await page.evaluate(() => window.port.postMessage({type:'msa-theme',dark:false}))
    await frame.locator('.light').waitFor()
    const light = await metrics()
    assert.ok(dark.fits && light.fits && dark.opaque && light.opaque, id)
    assert.notEqual(dark.background,light.background,id)
  }
})
