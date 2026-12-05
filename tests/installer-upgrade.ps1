# Run from apps after staging the signed 1.1.0 installer on a fresh GitHub-hosted runner.
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:RELEASE_TAG -ne 'v1.1.0') {
    throw 'This installation test requires the disposable GitHub-hosted Windows release runner.'
}
$candidate = (Resolve-Path -LiteralPath $Installer).Path
$prefs = Join-Path $env:APPDATA 'ai.mysimple.desktop'
$local = Join-Path $env:LOCALAPPDATA 'ai.mysimple.desktop'
if ((Test-Path -LiteralPath $prefs) -or (Test-Path -LiteralPath $local)) {
    throw 'An application profile already exists. The upgrade test requires a clean runner.'
}
$work = New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ("msa-upgrade-" + [guid]::NewGuid().ToString('N')))
$destination = Join-Path $work.FullName 'application'
$notes = Join-Path $work.FullName 'notes'
$title = 'Upgrade verification'
$content = 'This note survived the Windows installer upgrade.'

function Get-WebViewVersion {
    $runtimeId = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    foreach ($clients in 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients', 'HKCU:\Software\Microsoft\EdgeUpdate\Clients') {
        $version = Get-ItemPropertyValue -LiteralPath "$clients\$runtimeId" -Name pv -ErrorAction SilentlyContinue
        if ($version -and [version]$version -gt [version]'0.0.0.0') { return $version }
    }
}

function Initialize-WebView {
    $version = Get-WebViewVersion
    if (-not $version) {
        $bootstrap = Join-Path $work.FullName 'MicrosoftEdgeWebview2Setup.exe'
        Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrap -MaximumRetryCount 3
        $signature = Get-AuthenticodeSignature -LiteralPath $bootstrap
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.GetNameInfo('SimpleName', $false) -ne 'Microsoft Corporation') {
            throw 'Microsoft WebView2 bootstrapper publisher could not be verified.'
        }
        $setup = Start-Process -FilePath $bootstrap -ArgumentList '/silent /install' -WindowStyle Hidden -PassThru
        if (-not $setup.WaitForExit(300000)) { $setup.Kill($true); throw 'WebView2 prerequisite installation timed out.' }
        $version = Get-WebViewVersion
        if (-not $version) { throw "WebView2 prerequisite missing after bootstrapper exit $($setup.ExitCode)." }
    }
    Write-Host "Evergreen WebView2 Runtime $version"
}

function Install-Version([string]$Setup, [string]$Expected) {
    # NSIS requires /D to be the last argument, with no quotes around the path.
    $process = Start-Process -FilePath $Setup -ArgumentList "/S /D=$destination" -PassThru -WindowStyle Hidden
    if (-not $process.WaitForExit(120000)) { $process.Kill($true); throw "Installer timed out: $Expected" }
    if ($process.ExitCode -ne 0) { throw "Installer $Expected failed with exit code $($process.ExitCode)" }
    $apps = @(Get-ChildItem -LiteralPath $destination -File -Filter '*.exe' | Where-Object {
        $_.Name -notmatch '^uninstall' -and $_.VersionInfo.ProductName -eq 'My Simple AI' -and
        $_.VersionInfo.ProductVersion -eq $Expected
    })
    if ($apps.Count -ne 1) { throw "Expected one installed My Simple AI $Expected under $destination." }
    return $apps[0].FullName
}

function Assert-Running($App) {
    $App.Refresh()
    if ($App.HasExited) { throw ('Installed application exited with code 0x{0:X8}.' -f $App.ExitCode) }
}

function Assert-AccessibleNote($App) {
    Add-Type -AssemblyName WindowsBase, UIAutomationTypes, UIAutomationClient
    $element = [System.Windows.Automation.AutomationElement]
    $scope = [System.Windows.Automation.TreeScope]
    $pidMatch = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $App.Id)
    $titleMatch = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $title)
    $bodyMatch = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $content)
    $textMatch = [System.Windows.Automation.PropertyCondition]::new($element::IsTextPatternAvailableProperty, $true)
    $deadline = [DateTime]::UtcNow.AddSeconds(50)
    $sawTitle = $false
    do {
        Assert-Running $App
        $windows = $element::RootElement.FindAll($scope::Children, $pidMatch)
        foreach ($window in $windows) {
            try {
                if (-not $window.FindFirst($scope::Descendants, $titleMatch)) { continue }
                $sawTitle = $true
                if ($window.FindFirst($scope::Descendants, $bodyMatch)) { return }
                foreach ($doc in $window.FindAll($scope::Descendants, $textMatch)) {
                    $text = $doc.GetCurrentPattern([System.Windows.Automation.TextPattern]::Pattern)
                    if ($text.DocumentRange.GetText(16384).Contains($content)) { return }
                }
            } catch [System.Windows.Automation.ElementNotAvailableException] { }
        }
        Start-Sleep -Milliseconds 300
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "UI Automation could not read the open note. Application alive, windows=$($windows.Count), saw title=$sawTitle."
}

function Assert-NoteOpens([string]$Exe, [string]$Expected) {
    $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
    $listener.Stop()
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.UseShellExecute = $false
    $start.WindowStyle = 'Hidden'
    $start.WorkingDirectory = Split-Path -LiteralPath $Exe
    $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--force-renderer-accessibility --remote-debugging-address=127.0.0.1 --remote-debugging-port=$port"
    $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $work.FullName 'webview-profile'
    $app = [Diagnostics.Process]::Start($start)
    try {
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        $cdp = $false
        do {
            Assert-Running $app
            try { $cdp = [bool](Invoke-RestMethod "http://127.0.0.1:$port/json/version" -TimeoutSec 1).webSocketDebuggerUrl }
            catch { }
            if (-not $cdp) { Start-Sleep -Milliseconds 200 }
        } until ($cdp -or [DateTime]::UtcNow -gt $deadline)
        if (-not $cdp) {
            Assert-AccessibleNote $app
            Write-Host "Installed $Expected displayed the note title and Markdown body through UI Automation."
            return
        }
        @'
const { chromium } = require('playwright-core')
const [port, title, content, version] = process.argv.slice(2)
;(async () => {
  const endpoint = 'http://127.0.0.1:' + port
  const browser = await chromium.connectOverCDP(endpoint, {timeout: 5000})
  try {
    const context = browser.contexts()[0]
    const page = context.pages()[0] ?? await context.waitForEvent('page', {timeout: 15000})
    page.setDefaultTimeout(20000)
    await page.waitForURL(url => url.origin === 'http://tauri.localhost')
    await page.locator('button.note-card').getByText(title, {exact: true}).click()
    await page.getByRole('heading', {name: title, exact: true, level: 2}).waitFor()
    await page.locator('[contenteditable="true"]').filter({hasText: content}).first().waitFor()
    if (version === '1.1.0') {
      const nav = page.getByRole('navigation', {name: 'Разделы настроек'})
      await page.getByRole('button', {name: 'Настройки', exact: true}).click()
      await nav.getByRole('button', {name: 'Плагины', exact: true}).click()
      for (const name of ['Модели', 'Чат и навыки', 'Память', 'Автотесты']) {
        const row = page.locator('.plugin-row').filter({has: page.getByText(name, {exact:true})})
        await row.getByRole('button', {name:'Подключить', exact:true}).click({timeout:45000})
        await nav.getByRole('button', {name, exact:true}).waitFor({timeout:45000})
      }
      console.log('The upgraded Windows installation connected all four catalog packages.')
    }
  } finally { await browser.close() }
})().catch(error => { console.error(error); process.exitCode = 1 })
'@ | node - $port $title $content $Expected
        if ($LASTEXITCODE -ne 0) { throw "The installed application did not open the saved note: $Exe" }
    } finally {
        if (-not $app.HasExited) {
            [void]$app.CloseMainWindow()
            if (-not $app.WaitForExit(5000)) { $app.Kill($true); $app.WaitForExit() }
        }
    }
}

$previous = Join-Path $work.FullName '1.0.0-setup.exe'
Initialize-WebView
$asset = 'https://github.com/Pauelbel/my_simple_ai/releases/download/v1.0.0/My-Simple-AI_windows-x86_64-setup.exe'
Invoke-WebRequest -Uri $asset -OutFile $previous -MaximumRetryCount 3
# Digest from the GitHub Releases API for the existing v1.0.0 asset.
if ((Get-FileHash -LiteralPath $previous -Algorithm SHA256).Hash -ne 'b2f44e8e95d36c9e0cb97f0cbaf8e8ab421865670e13a34f3a79868b2a9cd46b') {
    throw 'The downloaded 1.0.0 installer differs from the published baseline.'
}
$oldExe = Install-Version $previous '1.0.0'
New-Item -ItemType Directory -Path $prefs, $notes | Out-Null
$note = Join-Path $notes 'upgrade.md'
$settings = Join-Path $prefs 'notes-root.json'
[IO.File]::WriteAllText($note, "# $title`n`n$content`n")
[IO.File]::WriteAllText($settings, (ConvertTo-Json -InputObject $notes -Compress))
Assert-NoteOpens $oldExe '1.0.0'
$before = (Get-FileHash -LiteralPath $note).Hash
$newExe = Install-Version $candidate '1.1.0'
if ($newExe -ne $oldExe -or (Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json) -ne $notes -or
    (Get-FileHash -LiteralPath $note).Hash -ne $before) { throw 'Upgrade changed the install path, note directory or saved Markdown.' }
Assert-NoteOpens $newExe '1.1.0'
Write-Host 'Both installed releases opened the same note. Version 1.1.0 preserved its Markdown and storage setting.'
