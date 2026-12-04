$ErrorActionPreference = 'Stop'

$VeraCrypt = Join-Path $PSScriptRoot 'VeraCrypt\VeraCrypt-x64.exe'
$SessionFile = Join-Path $PSScriptRoot '.mypassword-session.json'
$Drive = 'V'
$DriveRoot = "${Drive}:\"

if (-not (Test-Path -LiteralPath $VeraCrypt -PathType Leaf)) {
    throw "VeraCrypt not found: $VeraCrypt"
}
if (-not (Test-Path -LiteralPath $DriveRoot)) {
    Write-Host 'V: is not mounted.'
    return
}

if (Test-Path -LiteralPath $SessionFile -PathType Leaf) {
    $Session = Get-Content -LiteralPath $SessionFile -Raw | ConvertFrom-Json
    $Browser = Get-Process -Id $Session.ProcessId -ErrorAction SilentlyContinue

    if ($Browser) {
        $SameProcess = ($Browser.Path -eq $Session.ChromePath) -and
            ($Browser.StartTime.ToUniversalTime().Ticks -eq $Session.StartedUtcTicks)
        if (-not $SameProcess) {
            throw 'Chrome process identity changed. Close the vault window manually and retry.'
        }
        if (-not $Browser.CloseMainWindow()) {
            throw 'Could not close the vault Chrome window. Close it manually and retry.'
        }
        if (-not $Browser.WaitForExit(15000)) {
            throw 'Vault Chrome is still open. Close it manually and retry.'
        }
    }
} else {
    Write-Host 'No launch session found. Close the vault Chrome window manually.'
    Read-Host 'Press Enter after closing it, or Ctrl+C to cancel'
}

Write-Host 'Close other files opened from V: before unmounting.'

$UnmountArgs = "/q /u $Drive /w"
Start-Process -FilePath $VeraCrypt -ArgumentList $UnmountArgs -Verb RunAs -Wait

if (Test-Path -LiteralPath $DriveRoot) {
    throw 'V: is still mounted. Close applications using it and retry.'
}
if (Test-Path -LiteralPath $SessionFile) {
    Remove-Item -LiteralPath $SessionFile
}
Write-Host 'V: unmounted; VeraCrypt password cache wiped.'
