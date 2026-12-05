// Windows/WebView2 smoke, fresh application identity and temporary notes per invocation.
// Run with the portable GNU Rust environment. --live tests the GitHub download buttons.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

if (process.platform !== 'win32') throw Error('This smoke needs Windows/WebView2.')
const root = fileURLToPath(new URL('../', import.meta.url))
const apps = join(root, 'apps')
const require = createRequire(join(apps, 'package.json'))
const { chromium } = require('playwright-core')
const live = process.argv.includes('--live')
const id = 'ai.mysimple.desktop.release-qa-' + randomBytes(8).toString('hex')
const target = join(apps, 'src-tauri', 'target', 'models-rc')
const dist = join(target, 'release-ui')
const notes = await mkdtemp(join(tmpdir(), 'msa-package-notes-'))
const prefs = join(process.env.APPDATA, id)
const cfg = {
  identifier: id, build: { frontendDist: './target/models-rc/release-ui' },
  app: { windows: [{ label: 'main', title: 'My Simple AI plugin verification', visible: false, width: 900, height: 600, minWidth: 900, minHeight: 600 }] }
}
function build(bin, args, extra) {
  const result = spawnSync(bin, args, { cwd: apps, windowsHide: true, stdio: 'inherit', env: { ...process.env, ...extra } })
  if (result.status !== 0) throw result.error ?? Error('Build failed: ' + bin)
}
build(process.execPath, [join(apps, 'node_modules/vite/bin/vite.js'), 'build', '--outDir', dist, '--emptyOutDir', '--logLevel', 'warn'], { VITE_MSA_MODELS_HOST: '' })
build('cargo.exe', ['build', '--manifest-path', 'src-tauri/Cargo.toml', '--locked', '--offline', '--bin', 'my-simple-ai',
  '--features', 'tauri/custom-protocol', '--target', 'x86_64-pc-windows-gnu'], { CARGO_TARGET_DIR: target, TAURI_CONFIG: JSON.stringify(cfg) })
await mkdir(prefs, { recursive: false })
await writeFile(join(prefs, 'notes-root.json'), JSON.stringify(notes), { flag: 'wx' })
const listen = server => new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
const close = server => new Promise(resolve => server.close(resolve))
const sleep = n => new Promise(resolve => setTimeout(resolve, n))
const requests = []
const model = createServer(async (req, res) => {
  res.setHeader('content-type', 'application/json')
  if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'smoke-local' }] }))
  if (req.url !== '/v1/chat/completions') return res.writeHead(404).end('{}')
  let body = ''
  for await (const chunk of req) body += chunk
  const { messages } = JSON.parse(body)
  requests.push(messages)
  const extracting = messages[0]?.content.startsWith('Extract at most one')
  res.end(JSON.stringify({ choices: [{ message: { content: extracting ? '{"fact":null}' : 'Готово' } }] }))
})
await listen(model)
const endpoint = 'http://127.0.0.1:' + model.address().port
const executable = join(target, 'x86_64-pc-windows-gnu/debug/my-simple-ai.exe')
const listings = JSON.parse(await readFile(join(root, 'plugins/listings.json'), 'utf8'))
let app, browser, page
const errors = []
async function start() {
  const reservation = createServer()
  await listen(reservation)
  const port = reservation.address().port
  await close(reservation)
  const debug = 'http://127.0.0.1:' + port
  app = spawn(executable, [], {
    cwd: apps, windowsHide: true, stdio: 'ignore', env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=' + port
    }
  })
  const deadline = Date.now() + 20000
  while (Date.now() < deadline) {
    if (app.exitCode !== null) throw Error('App exited: ' + app.exitCode)
    try { browser = await chromium.connectOverCDP(debug, { timeout: 800 }); break } catch { }
    await sleep(200)
  }
  if (!browser) throw Error('Windows app started without a WebView2 debug connection.')
  const context = browser.contexts()[0]
  page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 10000 })
  page.setDefaultTimeout(15000)
  page.on('pageerror', e => errors.push(e.message))
  page.on('console', msg => { if (msg.type() === 'error') console.error('WebView2:', msg.text()) })
  await page.waitForURL(u => u.hostname === 'tauri.localhost')
  await page.getByRole('button', { name: 'Новая заметка' }).waitFor()
  assert.equal(await invoke('get_notes_root'), notes, 'Only the isolated notes directory may be used.')
}
async function stop() {
  if (app && app.exitCode === null && app.signalCode === null) {
    const exited = new Promise(resolve => app.once('exit', resolve))
    if (page && !page.isClosed()) void invoke('plugin:window|close', { label: 'main' }).catch(() => { })
    await Promise.race([exited, sleep(2000)])
    if (app.exitCode === null && app.signalCode === null) app.kill()
    await exited
  }
  await browser?.close().catch(() => { })
  browser = undefined
  app = undefined
}
const invoke = (command, args) => page.evaluate(([command, args]) => Promise.race([
  window.__TAURI_INTERNALS__.invoke(command, args), new Promise((_, reject) => setTimeout(() => reject(Error(command + ' timed out')), 12000)),
]), [command, args])
const tab = name => page.getByRole('navigation', { name: 'Разделы настроек' }).getByRole('button', { name, exact: true })
const button = (where, name) => where.getByRole('button', { name, exact: true })
const settings = () => button(page, 'Настройки').click()
const rail = name => page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name, exact: true })
const manager = async () => { await settings(); await tab('Плагины').click() }
const row = id => page.locator('.plugin-row').filter({ has: page.getByText(listings[id][0], { exact: true }) })
const frame = id => page.frameLocator('iframe[title="' + listings[id][0] + '"]')
async function install(id) {
  await manager()
  if (live) await button(row(id), 'Подключить').click()
  else {
    const details = page.locator('details').filter({ hasText: 'Подключение из файла' })
    if (!await details.evaluate(el => el.open)) await details.locator('summary').click()
    await details.locator('input[type=file]').setInputFiles(join(root, 'plugins', id, 'package.json'))
    await button(details, 'Проверить и подключить').click()
  }
  await tab(listings[id][0]).waitFor()
  await rail(listings[id][0]).waitFor()
  console.log('Installed', id, live ? 'from GitHub' : 'from package.json')
}
async function open(id) {
  const shortcut = rail(listings[id][0])
  await shortcut.click()
  await page.getByRole('heading', { name: listings[id][0], level: 1, exact: true }).waitFor()
  assert.equal(await shortcut.getAttribute('aria-current'), 'page')
  const f = frame(id)
  await f.locator('html.plugin-frame').waitFor()
  return f
}

async function checkProjectPicker(qa) {
  const project = await mkdtemp(join(tmpdir(), 'msa-scenario-'))
  await mkdir(join(project, 'scenarios'))
  const selected = join(project, 'scenarios', 'test_local.py')
  await writeFile(selected, 'def test_local(): assert 1 + 1 == 2\n')
  const controls = `
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $ae = [System.Windows.Automation.AutomationElement]
    $tree = [System.Windows.Automation.TreeScope]
    $pidMatch = [System.Windows.Automation.PropertyCondition]::new($ae::ProcessIdProperty,[int]$env:MSA_SMOKE_PID)
    $titleMatch = [System.Windows.Automation.PropertyCondition]::new($ae::ClassNameProperty,'#32770')
    $condition = [System.Windows.Automation.AndCondition]::new($pidMatch,$titleMatch)
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do { $dialog=$root.FindFirst($tree::Children,$condition); if ($dialog) { break }; Start-Sleep -Milliseconds 100 } until ([DateTime]::UtcNow -gt $deadline)
    if (!$dialog) { throw 'No file chooser in the isolated application' }
    function Find-Control($className,$automationId) {
      $classMatch = [System.Windows.Automation.PropertyCondition]::new($ae::ClassNameProperty,$className)
      $idMatch = [System.Windows.Automation.PropertyCondition]::new($ae::AutomationIdProperty,$automationId)
      return $dialog.FindFirst($tree::Descendants,[System.Windows.Automation.AndCondition]::new($classMatch,$idMatch))
    }
    $edit = Find-Control 'Edit' '1148'
    $ok = Find-Control 'Button' '1'
    if (!$edit.Current.NativeWindowHandle -or !$ok.Current.NativeWindowHandle) { throw 'Filename or confirmation control not available' }
    if ($edit.Current.ProcessId -ne [int]$env:MSA_SMOKE_PID -or $ok.Current.ProcessId -ne [int]$env:MSA_SMOKE_PID) { throw 'Unexpected file chooser process' }
    Add-Type -Namespace Smoke -Name Dialog -MemberDefinition @'
[DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)]
public static extern IntPtr SetText(IntPtr hwnd, uint msg, IntPtr param, string text);
[DllImport("user32.dll", EntryPoint="PostMessageW")]
public static extern bool Click(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
'@
    if ([Smoke.Dialog]::SetText([IntPtr]$edit.Current.NativeWindowHandle,12,[IntPtr]::Zero,$env:MSA_SMOKE_FILE) -eq [IntPtr]::Zero) { throw 'Could not set the fixture path' }
    if (![Smoke.Dialog]::Click([IntPtr]$ok.Current.NativeWindowHandle,245,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Could not confirm the selected scenario' }
  `
  await button(qa, 'Выбрать сценарии').click()
  const windir = process.env.SystemRoot
  const result = spawnSync(join(windir, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
    ['-NoProfile', '-NonInteractive', '-Command', "$ErrorActionPreference='Stop'\n" + controls],
    { env: { ...process.env, MSA_SMOKE_PID: String(app.pid), MSA_SMOKE_FILE: selected }, windowsHide: true, stdio: 'inherit', timeout: 20000 })
  assert.equal(result.status, 0, 'The native dialog must select the temporary scenario.')
  await qa.getByText('test_local: пройден', { exact: true }).waitFor()
  assert.ok((await qa.locator('code').innerText()).includes(join(project, 'runs')))
}
async function run() {
  await start()
  await button(page, 'Новая заметка').click()
  const input = page.getByRole('textbox', { name: 'Имя заметки' })
  await input.fill('Проверка каталога')
  await input.press('Enter')
  await page.getByRole('heading', { name: 'Проверка каталога', level: 2 }).waitFor()
  await settings()
  for (const id of Object.keys(listings)) await install(id)
  const models = await open('models')
  const address = models.getByRole('textbox', { name: 'Адрес сервера' })
  if (process.argv.includes('--ollama')) {
    await address.fill('http://127.0.0.1:11434')
    await button(models, 'Найти модели').click()
    await button(models, 'Проверить ответ').click()
    await models.getByText(/^Модель ответила: .+/).waitFor({ timeout: 135000 })
    console.log('Live Ollama replied through the packaged Models tab.')
  }
  await address.fill('https://example.com')
  await button(models, 'Найти модели').click()
  await models.getByRole('alert').filter({ hasText: /локальный/ }).waitFor()
  await address.fill(endpoint)
  await button(models, 'Найти модели').click()
  await button(models, 'Проверить ответ').click()
  await models.getByText('Модель ответила: Готово').waitFor()
  const fact = 'Предпочитаю короткие ответы'
  const memory = await open('memory')
  await memory.getByRole('textbox', { name: 'Факт' }).fill(fact)
  await button(memory, 'Сохранить факт').click()
  await memory.getByText('Факт сохранён.').waitFor()
  const chat = await open('chat')
  await button(chat, 'Новый диалог').click()
  await chat.getByRole('checkbox', { name: /Использовать память/ }).check()
  await chat.getByRole('textbox', { name: 'Сообщение' }).fill('Что ты помнишь про меня?')
  await button(chat, 'Отправить').click()
  await chat.getByText('Готово', { exact: true }).waitFor()
  assert.ok(requests.some(dialogue => dialogue.some(m => m.role === 'system' && m.content.includes(fact))))
  const qa = await open('autotests')
  await button(qa, 'Проверить автотесты').click()
  await qa.getByText('Демотест прошёл.').waitFor({ timeout: 110000 })
  await qa.getByText(/: пройден$/).waitFor()
  if (process.argv.includes('--project-picker')) await checkProjectPicker(qa)
  for (const light of [false, true]) {
    if (light) { await settings(); await tab('Общие').click(); await page.getByRole('switch', { name: 'Тёмная тема' }).click() }
    for (const id of Object.keys(listings)) {
      const current = await open(id)
      const info = await current.locator('html').evaluate(el => {
        let parentDenied = false, storageDenied = false
        try { parent.document.title } catch { parentDenied = true }
        try { localStorage.length } catch { storageDenied = true }
        return {
          light: el.classList.contains('light'), fits: el.scrollWidth <= el.clientWidth + 1,
          origin: self.origin, parentDenied, storageDenied
        }
      })
      assert.deepEqual(info, { light, fits: true, origin: 'null', parentDenied: true, storageDenied: true }, id)
    }
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
  }
  await stop()
  await start()
  await settings()
  await open('memory')
  await frame('memory').getByText(fact, { exact: true }).waitFor()
  await open('chat')
  await frame('chat').getByText('Готово', { exact: true }).waitFor()
  for (const id of Object.keys(listings)) {
    await manager()
    await button(row(id), 'Отключить').click()
    await tab(listings[id][0]).waitFor({ state: 'detached' })
    assert.equal(await rail(listings[id][0]).count(), 0)
    if (id === 'models') {
      await assert.rejects(invoke('release_model_request', { action: 'list', server: endpoint }), /подключ|отключ|установ/i)
      await open('chat')
      await frame('chat').getByText('Готово', { exact: true }).waitFor()
      await frame('chat').getByRole('textbox', { name: 'Сообщение' }).fill('Черновик без модели')
      assert.ok(await button(frame('chat'), 'Отправить').isDisabled())
      await manager()
    }
    await button(row(id), 'Подключить снова').click()
    await open(id)
    if (id === 'models') assert.equal(await frame(id).getByRole('textbox', { name: 'Адрес сервера' }).inputValue(), endpoint + '/v1')
    if (id === 'memory') await frame(id).getByText(fact, { exact: true }).waitFor()
    if (id === 'chat') assert.equal(await frame(id).getByRole('textbox', { name: 'Сообщение' }).inputValue(), 'Черновик без модели')
  }
  for (const id of Object.keys(listings)) {
    await manager()
    await button(row(id), 'Удалить полностью').click()
    await button(page.getByRole('dialog'), 'Отмена').click()
    await tab(listings[id][0]).waitFor()
    await button(row(id), 'Удалить полностью').click()
    await button(page.getByRole('dialog'), 'Удалить').click()
    await tab(listings[id][0]).waitFor({ state: 'detached' })
    assert.equal(await rail(listings[id][0]).count(), 0)
  }
  assert.deepEqual(await invoke('release_current'), [])
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByText('Проверка каталога', { exact: true }).first().waitFor()
  assert.deepEqual(errors, [])
  console.log('Four real package installs, plugin actions, themes, restart, disable, reconnect, removal and notebook isolation passed.')
}
try {
  await run()
} catch (error) {
  if (page && !page.isClosed()) {
    console.error('App state:', page.url(), await page.locator('body').innerText({ timeout: 1000 }).catch(() => ''), errors)
  }
  throw error
} finally {
  await stop()
  await close(model)
}
