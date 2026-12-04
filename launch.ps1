$ErrorActionPreference = 'Stop'

$Root = $PSScriptRoot
$VeraCrypt = Join-Path $Root 'VeraCrypt\VeraCrypt-x64.exe'
$Vault = Join-Path $Root 'Vault.hc'
$Index = Join-Path $Root 'index.html'
$Drive = 'V'
$DriveRoot = "${Drive}:\"
$SessionFile = Join-Path $Root '.mypassword-session.json'

foreach ($file in @($VeraCrypt, $Vault, $Index)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        throw "File not found: $file"
    }
}

if ((Get-PSDrive -Name $Drive -ErrorAction SilentlyContinue) -or
    (Test-Path -LiteralPath $DriveRoot)) {
    throw "Drive ${Drive}: is already occupied."
}

$ChromeCandidates = @(
    "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
    "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe"
    "$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe"
)
$Chrome = $ChromeCandidates |
    Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } |
    Select-Object -First 1

if (-not $Chrome) {
    $Command = Get-Command chrome.exe -ErrorAction SilentlyContinue
    if ($Command) { $Chrome = $Command.Source }
}
if (-not $Chrome) { throw 'Chrome not found.' }

Write-Host 'Starting VeraCrypt...'
$MountArgs = "/q /v `"$Vault`" /l $Drive /a /c n /h n /secureDesktop y"
Start-Process -FilePath $VeraCrypt -ArgumentList $MountArgs -Verb RunAs -Wait

$Mounted = $false
for ($i = 0; $i -lt 20; $i++) {
    if (Test-Path -LiteralPath $DriveRoot) {
        $Mounted = $true
        break
    }
    Start-Sleep -Milliseconds 500
}
if (-not $Mounted) {
    throw 'Mount failed or was cancelled. Check VeraCrypt and the volume password.'
}

$ProfileDir = Join-Path $DriveRoot '.mypassword-chrome'
$PageURI = ([System.Uri]::new($Index)).AbsoluteUri
$ChromeArgs = "--user-data-dir=`"$ProfileDir`" --incognito --new-window --no-first-run --no-default-browser-check `"$PageURI`""
$Browser = Start-Process -FilePath $Chrome -ArgumentList $ChromeArgs -PassThru
Start-Sleep -Milliseconds 500
if ($Browser.HasExited) {
    throw 'Chrome exited before the vault window opened. Vault remains mounted.'
}

@{
    ProcessId = $Browser.Id
    StartedUtcTicks = $Browser.StartTime.ToUniversalTime().Ticks
    ChromePath = $Chrome
} | ConvertTo-Json | Set-Content -LiteralPath $SessionFile -Encoding UTF8

Write-Host 'Vault mounted; dedicated Incognito Chrome window opened.'
