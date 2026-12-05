param([switch]$CreateKey)
$ErrorActionPreference = 'Stop'
$directory = Join-Path $env:LOCALAPPDATA 'MySimpleAI-Publisher'
$file = Join-Path $directory 'plugins-ed25519.dpapi'
$signer = Join-Path $PSScriptRoot 'sign-release-plugins.mjs'
if ($CreateKey) {
    if (Test-Path -LiteralPath $file) { throw 'A publisher key already exists.' }
    [void][IO.Directory]::CreateDirectory($directory)
    $generated = & node $signer --create-key
    if ($LASTEXITCODE -ne 0) { throw 'Could not create the publisher key.' }
    $protected = ConvertTo-SecureString -String $generated -AsPlainText -Force | ConvertFrom-SecureString
    [IO.File]::WriteAllText($file, $protected)
    return
}
$secret = ConvertTo-SecureString (Get-Content -LiteralPath $file -Raw)
$credential = [Net.NetworkCredential]::new('', $secret)
$credential.Password | & node $signer
if ($LASTEXITCODE -ne 0) { throw 'Catalog signing failed.' }
