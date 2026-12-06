# Exercise real Shell links without pinning anything or changing the taskbar layout.
function New-IconFixture($Exe, $Pins, $Tray) {
    $shell = New-Object -ComObject WScript.Shell
    New-Item -ItemType Directory -Path $Pins -Force | Out-Null
    $pin = Join-Path $Pins 'My Simple AI.lnk'
    $other = Join-Path $Pins 'Simple Harness.lnk'
    if ((Test-Path -LiteralPath $pin) -or (Test-Path -LiteralPath $other)) { throw 'Expected an empty pin fixture.' }
    foreach ($path in $pin, $other) {
        $link = $shell.CreateShortcut($path)
        $link.TargetPath = if ($path -eq $pin) { $Exe } else { "$env:WINDIR\System32\notepad.exe" }
        $link.Arguments = '--preserve'
        $link.IconLocation = "$env:WINDIR\System32\shell32.dll,1"
        $link.Save()
    }
    $id = [guid]::NewGuid().ToString('N')
    $key = "$Tray\$id"
    New-Item -Path $key -Force | Out-Null
    New-ItemProperty $key ExecutablePath -Value $Exe | Out-Null
    New-ItemProperty $key InitialTooltip -Value 'My Simple AI' | Out-Null
    New-ItemProperty $key IconSnapshot -PropertyType Binary -Value ([byte[]](0,1,2)) | Out-Null
    New-ItemProperty $key IsPromoted -PropertyType DWord -Value 1 | Out-Null
    return @{ Pin = $pin; Other = $other; OtherHash = (Get-FileHash $other).Hash; Tray = $key }
}

function Assert-InstalledIcons($Exe, $Desktop, $Programs, $Uninstall, $Fixture, $Source) {
    $shell = New-Object -ComObject WScript.Shell
    $hash = (Get-FileHash -LiteralPath $Source).Hash
    $ico = Join-Path (Split-Path $Exe) "Simple-Harness-$($hash.Substring(0,12)).ico"
    if (!(Test-Path -LiteralPath $ico) -or (Get-FileHash $ico).Hash -ne $hash) {
        throw 'Missing or stale installed Windows icon.'
    }
    if ((Get-ItemPropertyValue -LiteralPath $Uninstall -Name DisplayIcon) -ne ('"' + $ico + '",0')) {
        throw 'The installed programs list still points at a cached icon.'
    }
    foreach ($file in "$Desktop\Simple Harness.lnk", "$Programs\Simple Harness.lnk", $Fixture.Pin) {
        if (!(Test-Path -LiteralPath $file)) { throw "Missing shortcut: $file" }
        $link = $shell.CreateShortcut($file)
        if ($link.TargetPath -ne $Exe -or $link.IconLocation -ne "$ico,0" -or $link.Description -ne 'Simple Harness') {
            throw "Wrong target, icon or description: $file ($($link.IconLocation))"
        }
    }
    if ($shell.CreateShortcut($Fixture.Pin).Arguments -ne '--preserve' -or
        (Get-FileHash $Fixture.Other).Hash -ne $Fixture.OtherHash) { throw 'Changed pin arguments or an unrelated shortcut.' }
    $record = Get-ItemProperty -LiteralPath $Fixture.Tray
    $raw = [IO.File]::ReadAllBytes($Source)
    $entry = 6
    while ($entry -lt 6 + 16 * [BitConverter]::ToUInt16($raw,4) -and $raw[$entry] -ne 32) { $entry += 16 }
    $bytes = [BitConverter]::ToInt32($raw,$entry+8)
    $offset = [BitConverter]::ToInt32($raw,$entry+12)
    if ($record.InitialTooltip -ne 'Simple Harness' -or $record.IsPromoted -ne 1 -or
        [Convert]::ToBase64String($record.IconSnapshot) -ne [Convert]::ToBase64String($raw,$offset,$bytes)) {
        throw 'Tray icon, title or visibility did not migrate correctly.'
    }
    Write-Host 'Verified installed icon, Windows shortcuts, pin, tray and installed programs list.'
}
