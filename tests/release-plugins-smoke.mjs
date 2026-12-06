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
const upgrade = process.argv.includes('--upgrade')
const staged = process.argv.includes('--staged')
assert.ok(!staged || (!live && !upgrade), 'Staged receipts are a separate offline verification mode.')
const audit = process.env.MSA_IMPECCABLE
let debugPort
const id = 'ai.mysimple.desktop.release-qa-' + randomBytes(8).toString('hex')
const target = join(apps, 'src-tauri', 'target', 'models-rc')
const dist = join(target, 'release-ui')
const notes = await mkdtemp(join(tmpdir(), 'msa-package-notes-'))
const prefs = join(process.env.APPDATA, id)
const cfg = {
  identifier: id, build: { frontendDist: './target/models-rc/release-ui' },
  app: { windows: [{ label: 'main', title: 'My Simple AI plugin verification', visible: !!audit, width: 900, height: 600, minWidth: 900, minHeight: 600 }] }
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
  if (req.url === '/fixture') {
    res.setHeader('content-type', 'text/html;charset=utf-8')
    return res.end('<title>Проверка</title><label>Город <input></label><button onclick="document.querySelector(&quot;p&quot;).textContent=this.previousElementSibling.firstElementChild.value">Показать</button><p>Форма</p>')
  }
  res.setHeader('content-type', 'application/json')
  if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'smoke-local' }] }))
  if (req.url !== '/v1/chat/completions') return res.writeHead(404).end('{}')
  let body = ''
  for await (const chunk of req) body += chunk
  const { messages } = JSON.parse(body)
  requests.push(messages)
  if (Array.isArray(messages.at(-1)?.content)) return res.end(JSON.stringify({ choices:[{message:{content:'Изображение получено'}}] }))
  if (messages[0]?.content.includes('Каждый ход')) {
    const state = JSON.parse(messages.at(-1).content)
    const target = state.page?.elements.find(item => item.role === 'button')
    const click = messages[1].content.includes('выполни нажатие') && target && state.steps.length === 1
    const decision = click ? {kind:'click',ref:target.ref} : {kind:'answer',text:'Страница проверена'}
    return res.end(JSON.stringify({choices:[{message:{content:JSON.stringify(decision)}}]}))
  }
  const extracting = messages[0]?.content.startsWith('Extract at most one')
  res.end(JSON.stringify({ choices: [{ message: { content: extracting ? '{"fact":null}' : 'Готово' } }] }))
})
await listen(model)
const endpoint = 'http://127.0.0.1:' + model.address().port
const executable = join(target, 'x86_64-pc-windows-gnu/debug/my-simple-ai.exe')
const listings = JSON.parse(await readFile(join(root, 'plugins/listings.json'), 'utf8'))
if (staged) {
  const receipts = join(process.env.LOCALAPPDATA,id,'plugins','packages-v3')
  await mkdir(receipts,{recursive:true})
  const catalog = (await readFile(join(root,'plugins/catalog-workspaces.signed.json'))).toString('base64')
  for(const name of Object.keys(listings)){
    const pkg = (await readFile(join(root,'plugins',name,'package.json'))).toString('base64')
    await writeFile(join(receipts,name+'.json'),JSON.stringify({enabled:true,catalog,package:pkg}),{flag:'wx'})
  }
}
if (upgrade) {
  const receipts = join(process.env.LOCALAPPDATA, id, 'plugins', 'packages-v3')
  await mkdir(receipts, {recursive:true})
  const catalog = (await readFile(join(root, 'plugins/catalog-v3.signed.json'))).toString('base64')
  for (const name of Object.keys(listings)) {
    const old = spawnSync('git', ['show', 'plugin-' + name + '-v1.0.0:plugins/' + name + '/package.json'], {cwd:root, windowsHide:true})
    assert.equal(old.status, 0)
    await writeFile(join(receipts, name + '.json'), JSON.stringify({enabled:true, catalog, package:old.stdout.toString('base64')}), {flag:'wx'})
  }
}
let app, browser, page
const errors = []
async function start() {
  const reservation = createServer()
  await listen(reservation)
  const port = debugPort = reservation.address().port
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
  const version = JSON.parse(await readFile(join(root, 'plugins', id, 'package.json'), 'utf8')).version
  if (upgrade) await row(id).getByText('1.0.0', { exact:true }).waitFor()
  if (live) await button(row(id), upgrade ? 'Обновить до ' + version : 'Подключить').click()
  else {
    const details = page.locator('details').filter({ hasText: 'Подключение из файла' })
    if (!await details.evaluate(el => el.open)) await details.locator('summary').click()
    await details.locator('input[type=file]').setInputFiles(join(root, 'plugins', id, 'package.json'))
    await button(details, 'Проверить и подключить').click()
  }
  await row(id).getByText(version, { exact:true }).waitFor()
  await tab(listings[id][0]).waitFor()
  const shortcut = rail(listings[id][0])
  await tab(listings[id][0]).locator('svg path').waitFor()
  if (['models', 'memory'].includes(id)) assert.equal(await shortcut.count(), 0)
  else await shortcut.locator('svg path').waitFor()
  console.log(upgrade ? 'Updated' : 'Installed', id, live ? 'from GitHub' : 'from package.json')
}
async function open(id, settingsOnly = false) {
  if (settingsOnly || ['models', 'memory'].includes(id)) {
    await settings()
    await tab(listings[id][0]).click()
    const f = frame(id)
    await f.locator('html.plugin-frame').waitFor()
    return f
  }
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
async function recordTest(workspace) {
  const name = 'MSA-record-' + randomBytes(8).toString('hex')
  let clicks = 0
  const fixture = createServer((req, res) => {
    if (req.url === '/checked') { clicks++; return res.end('ok') }
    res.setHeader('content-type', 'text/html;charset=utf-8')
    res.end('<title>' + name + '</title><button data-testid="confirm" onclick="fetch(\'/checked\')">' + name + '</button>')
  })
  await listen(fixture)
  try {
    await workspace.getByRole('textbox', { name: 'Адрес сайта' }).fill('http://127.0.0.1:' + fixture.address().port)
    await button(workspace, 'Начать запись').click()
    await workspace.getByText(/Запись активна/).waitFor({ timeout: 30000 })
    const click = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `
      Add-Type -AssemblyName WindowsBase,UIAutomationTypes,UIAutomationClient
      $ae = [System.Windows.Automation.AutomationElement]
      $scope = [System.Windows.Automation.TreeScope]
      $condition = [System.Windows.Automation.PropertyCondition]::new($ae::NameProperty, $env:MSA_TEST_CLICK)
      $end = [datetime]::UtcNow.AddSeconds(12)
      do {
        foreach ($win in $ae::RootElement.FindAll($scope::Children, [System.Windows.Automation.Condition]::TrueCondition)) {
          if ($win.Current.Name -notlike "$env:MSA_TEST_CLICK*") { continue }
          $element = $win.FindFirst($scope::Descendants, $condition)
          if ($element -and $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
            $element.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            exit 0
          }
          foreach ($match in $win.FindAll($scope::Descendants, $condition)) {
            if ($match.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
              $match.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
              exit 0
            }
          }
        }
        Start-Sleep -Milliseconds 150
      } while ([datetime]::UtcNow -lt $end)
      exit 1
    `], { windowsHide: true, timeout: 18000, env: { ...process.env, MSA_TEST_CLICK: name } })
    assert.equal(click.status, 0, 'The isolated Edge window must expose the fixture button')
    await workspace.getByRole('combobox', { name: 'Локатор', exact: true }).first().waitFor()
    await button(workspace, 'Остановить').click()
    await workspace.getByRole('textbox', {name:'Имя сценария'}).fill('sidebar')
    await button(workspace, 'Сохранить тест').click()
    await workspace.getByText('test_sidebar.py', {exact:true}).waitFor()
    await button(workspace, 'Запустить все тесты').click()
    await workspace.getByText('Прошёл', {exact:true}).first().waitFor({timeout:60000})
    assert.ok(clicks >= 2, 'The recorded scenario must click the fixture again')
    console.log('Recorded an Edge interaction, saved Python and replayed it from the project.')
  } finally { await close(fixture) }
}
async function run() {
  await start()
  await button(page, 'Новая заметка').click()
  const input = page.getByRole('textbox', { name: 'Имя заметки' })
  await input.fill('Проверка каталога')
  await input.press('Enter')
  await page.getByRole('heading', { name: 'Проверка каталога', level: 2 }).waitFor()
  await detect('notes')
  await settings()
  await detect('settings')
  if (upgrade) {
    const legacy = await open('chat')
    await button(legacy, 'Новый диалог').click()
    await legacy.getByRole('textbox', {name:'Сообщение'}).fill('Черновик пакета 1.0.0')
    await page.waitForFunction(() => localStorage.getItem('my-simple-ai.plugins.release.chat.v1')?.includes('Черновик пакета 1.0.0'))
  }
  if (!staged) for (const id of Object.keys(listings)) await install(id)
  if (upgrade) {
    const chat = await open('chat')
    assert.equal(await chat.getByRole('textbox', {name:'Сообщение'}).inputValue(), 'Черновик пакета 1.0.0')
    console.log('Previous chat draft survived the upgrade of all four signed packages.')
  }
  const models = await open('models')
  const address = models.getByRole('textbox', { name: 'Адрес сервера' })
  if (process.argv.includes('--ollama') || process.argv.includes('--vision')) {
    await address.fill('http://127.0.0.1:11434')
    await button(models, 'Найти модели').click()
    await button(models, 'Проверить ответ').click()
    await models.getByText(/^Модель ответила: .+/).waitFor({ timeout: 135000 })
    console.log('Live Ollama replied through the packaged Models tab.')
    if(process.argv.includes('--vision')){
      const actual=await open('chat')
      await button(actual,'Новый диалог').click()
      await actual.locator('input[type=file]').setInputFiles(join(apps,'src-tauri/icons/icon.png'))
      await actual.getByRole('img',{name:'icon.png'}).waitFor()
      const message=actual.getByRole('textbox',{name:'Сообщение'})
      await message.fill('Что изображено на этой картинке? Ответь двумя словами.')
      await message.press('Enter')
      await actual.locator('.answer, [role=alert]:not([hidden])').first().waitFor({timeout:95000})
      const description=await actual.locator('.answer').first().innerText()
      console.log('Vision result for the app icon:',description.slice(0,130))
      assert.ok(description.trim().length > 0)
      await button(actual,'Новый диалог').click()
      await button(actual,'Открыть браузер').click()
      const url=actual.getByRole('textbox',{name:'Адрес страницы'})
      await url.fill(endpoint+'/fixture')
      await url.press('Enter')
      await actual.getByRole('img',{name:'Содержимое активной вкладки'}).waitFor({timeout:25000})
      await message.fill('Как называется кнопка на этой странице? Ответь только её названием.')
      await message.press('Enter')
      await actual.locator('.answer, [role=alert]:not([hidden])').first().waitFor({timeout:180000})
      const answer=await actual.locator('.answer').first().innerText()
      console.log('Live Ollama page answer:',answer.slice(0,130))
      assert.match(answer,/Показать/i)
      await button(actual,'Закрыть браузер').click()
      await open('models')
    }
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
  await chat.getByText('Готово', { exact: true }).first().waitFor()
  assert.ok(requests.some(dialogue => dialogue.some(m => m.role === 'system' && m.content.includes(fact))))
  await (await open('chat', true)).getByRole('textbox', { name: 'Название навыка' }).waitFor()
  if (process.argv.includes('--chat-check')) {
    await checkChat()
    if (process.argv.includes('--chat-only')) { assert.deepEqual(errors,[]); return }
  }
  const workspace = await open('autotests')
  await workspace.getByRole('complementary', { name: 'Проекты автотестов' }).waitFor()
  await button(workspace, 'Новый проект').click()
  await workspace.getByRole('textbox', { name: 'Название проекта' }).fill('Локальная проверка')
  await button(workspace, 'Создать проект').click()
  await button(workspace, 'Локальная проверка').waitFor()
  await button(workspace, 'Записать тест').click()
  await workspace.getByRole('textbox', { name: 'Адрес сайта' }).waitFor()
  if (process.argv.includes('--record')) await recordTest(workspace)
  const qa = await open('autotests', true)
  await qa.getByRole('spinbutton', { name: 'Ждать загрузку страницы' }).waitFor()
  await button(qa, 'Проверить автотесты').click()
  await qa.getByText('Демотест прошёл.').waitFor({ timeout: 110000 })
  await qa.getByText(/: пройден$/).waitFor()
  if (process.argv.includes('--project-picker')) await checkProjectPicker(qa)
  for (const light of [false, true]) {
    if (light) { await settings(); await tab('Общие').click(); await page.getByRole('switch', { name: 'Тёмная тема' }).click() }
    for (const id of Object.keys(listings)) {
      const current = await open(id)
      if (id === 'chat') await current.getByRole('complementary', { name: 'Список чатов' }).waitFor()
      if (id === 'autotests') {
        await current.getByRole('complementary', { name: 'Прогоны' }).waitFor()
        await button(current, 'Локальная проверка').waitFor()
        if (process.argv.includes('--record')) await current.getByText('test_sidebar.py', {exact:true}).waitFor()
      }
      if (process.env.MSA_SMOKE_SCREENSHOTS) {
        await current.getByRole('heading').first().waitFor()
        await page.screenshot({ path: join(process.env.MSA_SMOKE_SCREENSHOTS, id + (light ? '-light' : '-dark') + '.png') })
      }
      await detect(id + (light ? '-light' : '-dark'))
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
    for (const f of page.frames().slice(1)) console.error('Plugin state:', (await f.locator('body').innerText({timeout: 1000}).catch(() => '')).slice(0, 1200))
    console.error('App state:', page.url(), await page.locator('body').innerText({ timeout: 1000 }).catch(() => ''), errors)
  }
  throw error
} finally {
  await stop()
  await close(model)
}

async function detect(name) {
  if (!audit) return
  const target = process.env.MSA_SMOKE_SCREENSHOTS
  assert.ok(target, 'Specify a directory for the audit files.')
  const scan = spawnSync('pwsh.exe', ['-NoProfile','-Command',
    '& $env:MSA_IMPECCABLE detect --cdp $env:MSA_QA_PORT --target tauri.localhost --json; exit $LASTEXITCODE'], {
    env:{...process.env, MSA_QA_PORT:String(debugPort)}, encoding:'utf8', windowsHide:true, timeout:100000, maxBuffer:8*1024*1024
  })
  if (scan.error) throw scan.error
  await writeFile(join(target,name+'.json'),scan.stdout || scan.stderr)
  assert.ok(Array.isArray(JSON.parse(scan.stdout)),scan.stderr)
  console.log('Impeccable',name,JSON.parse(scan.stdout).length,'findings')
}

async function checkChat() {
  const shots = process.env.MSA_SMOKE_SCREENSHOTS
  async function capture(name) {
    if (shots) await page.screenshot({path:join(shots,name+'.png')})
  }
  const settingsChat=await open('chat',true)
  await settingsChat.getByRole('spinbutton',{name:'Максимум действий на запрос'}).fill('7')
  await button(settingsChat,'Сохранить').click()
  await settingsChat.getByRole('checkbox',{name:/Подсветка/}).uncheck()
  await capture('browser-settings')
  await detect('browser-settings')
  let chat=await open('chat')
  await button(chat,'Новый диалог').click()
  await button(chat,'Добавить вложение').click()
  await button(chat,'Добавить файл').waitFor()
  const icon=await readFile(join(apps,'src-tauri/icons/icon.png'))
  const files=chat.locator('input[type=file]')
  await files.setInputFiles({name:'bad.txt',mimeType:'text/plain',buffer:Buffer.from('bad')})
  await chat.getByRole('alert').filter({hasText:'PNG'}).waitFor()
  await files.setInputFiles({name:'Тест.png',mimeType:'image/png',buffer:icon})
  await button(chat,'Убрать Тест.png').click()
  await chat.getByRole('textbox',{name:'Сообщение'}).evaluate((field,bytes)=>{
    const clipboardData=new DataTransfer()
    clipboardData.items.add(new File([Uint8Array.from(bytes)],'Пример.png',{type:'image/png'}))
    field.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}))
  },Array.from(icon))
  await chat.getByRole('img',{name:'Пример.png'}).waitFor()
  await stop()
  await start()
  chat=await open('chat')
  await chat.getByRole('img',{name:'Пример.png'}).waitFor()
  await button(chat,'Отправить').click()
  await chat.getByText('Изображение получено',{exact:true}).waitFor()
  assert.ok(requests.some(turn=>turn.at(-1).content?.[1]?.image_url?.url === 'data:image/png;base64,'+icon.toString('base64')))
  console.log('File validation, clipboard, draft restart and image-only model request passed.')
  await button(chat,'Открыть браузер').click()
  const address=chat.getByRole('textbox',{name:'Адрес страницы'})
  await address.fill('file:///C:/')
  await address.press('Enter')
  await chat.getByRole('alert').filter({hasText:'HTTP'}).waitFor()
  await address.fill(endpoint+'/fixture')
  await address.press('Enter')
  await chat.getByRole('img',{name:'Содержимое активной вкладки'}).waitFor({timeout:25000})
  const message=chat.getByRole('textbox',{name:'Сообщение'})
  const send=async text=>{await message.fill(text); await message.press('Enter')}
  await send('Подсвети кнопку «Показать»')
  await chat.getByRole('alert').filter({hasText:'выключена'}).waitFor()
  await send('Введи «Казань» в поле «Город» и нажми кнопку «Показать»')
  await chat.locator('.answer').filter({hasText:'Нажат элемент'}).waitFor()
  await send('Прочитай страницу')
  await chat.locator('.answer').filter({hasText:'Казань'}).waitFor()
  await send('Что на этой странице?')
  await chat.getByText('Страница проверена',{exact:true}).waitFor()
  assert.ok(requests.some(turn=>turn[0].content.includes('Каждый ход')&&turn.at(-1).content.includes('Казань')))
  const requestClick='На этой странице выполни нажатие на кнопку.'
  await send(requestClick)
  const confirmation = chat.getByRole('dialog',{name:'Действие в браузере'})
  await button(confirmation,'Отмена').click()
  await chat.getByRole('alert').filter({hasText:'остановлено'}).waitFor()
  assert.equal(await message.inputValue(), requestClick)
  await send(requestClick)
  await button(confirmation,'Разрешить').click()
  await chat.locator('.answer').filter({hasText:'Страница проверена'}).nth(1).waitFor()
  console.log('Approval and cancellation of model-driven browser actions passed.')
  await capture('browser-dark')
  await detect('browser-dark')
  await button(chat,'Новая вкладка').click()
  await button(chat,'Закрыть вкладку «Новая вкладка»').click()
  await chat.getByRole('img',{name:'Содержимое активной вкладки'}).waitFor()
  await settings()
  await tab('Общие').click()
  await page.getByRole('switch',{name:'Тёмная тема'}).click()
  chat=await open('chat')
  await button(chat,'Открыть браузер').click()
  await chat.getByRole('img',{name:'Содержимое активной вкладки'}).waitFor()
  await capture('browser-light')
  await detect('browser-light')
  assert.ok(await chat.locator('html').evaluate(e=>e.scrollWidth<=e.clientWidth+1))
  await button(chat,'Закрыть браузер').click()
  await settings()
  await tab('Общие').click()
  await page.getByRole('switch',{name:'Тёмная тема'}).click()
  chat=await open('chat')
  await button(chat,'Что ты помнишь про меня?').click()
  console.log('Chat sidebar browser, two tabs, command permissions, interaction, model inspection and themes passed.')
}
