param(
    [string]$OutputRoot
)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$version = (Get-Content -LiteralPath (Join-Path $project 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid release version.' }
$destination = if ($OutputRoot) { [IO.Path]::GetFullPath($OutputRoot) } else { Join-Path $project ("releases\v$version") }
$portable = Join-Path $destination 'Mypassword.Portable'
$zip = Join-Path $destination ("Mypassword-v$version-portable-win-x64.zip")
if ((Test-Path -LiteralPath $portable) -or (Test-Path -LiteralPath $zip)) {
    throw '发行目录或 ZIP 已存在；不会覆盖任何现有文件。'
}

$releaseExe = Join-Path $project 'src-tauri\target\x86_64-pc-windows-msvc\release\mypassword.exe'
$source = [ordered]@{
    'mypassword.exe' = $releaseExe
    'README.md' = (Join-Path $project 'README.md')
    'USER_GUIDE.zh-CN.md' = (Join-Path $project 'USER_GUIDE.zh-CN.md')
    'LICENSE' = (Join-Path $project 'LICENSE')
    'THIRD_PARTY_NOTICES.txt' = (Join-Path $project 'THIRD_PARTY_NOTICES.txt')
    'licenses/RUST_DEPENDENCY_LICENSES.txt' = (Join-Path $project 'licenses\RUST_DEPENDENCY_LICENSES.txt')
    'licenses/SIMPLE_ICONS_LICENSE.md' = (Join-Path $project 'licenses\SIMPLE_ICONS_LICENSE.md')
    'licenses/SIMPLE_ICONS_DISCLAIMER.md' = (Join-Path $project 'licenses\SIMPLE_ICONS_DISCLAIMER.md')
    'licenses/SIMPLE_ICONS_METADATA.json' = (Join-Path $project 'licenses\SIMPLE_ICONS_METADATA.json')
    'licenses/SIMPLE_ICONS_INVENTORY.tsv' = (Join-Path $project 'licenses\SIMPLE_ICONS_INVENTORY.tsv')
    'licenses/SIMPLE_ICONS_REVIEW.md' = (Join-Path $project 'licenses\SIMPLE_ICONS_REVIEW.md')
}
foreach ($item in $source.GetEnumerator()) {
    if (-not (Test-Path -LiteralPath $item.Value -PathType Leaf)) { throw "缺少发行白名单文件：$($item.Key)" }
}
if (-not (Test-Path -LiteralPath $destination)) { New-Item -ItemType Directory -Path $destination | Out-Null }
New-Item -ItemType Directory -Path $portable | Out-Null
New-Item -ItemType Directory -Path (Join-Path $portable 'licenses') | Out-Null
foreach ($item in $source.GetEnumerator()) {
    Copy-Item -LiteralPath $item.Value -Destination (Join-Path $portable $item.Key) -ErrorAction Stop
    if ($item.Key -eq 'mypassword.exe') {
        $sourceHash = (Get-FileHash -LiteralPath $releaseExe -Algorithm SHA256).Hash
        $copiedHash = (Get-FileHash -LiteralPath (Join-Path $portable 'mypassword.exe') -Algorithm SHA256).Hash
        if ($sourceHash -ne $copiedHash) { throw 'Release EXE copy hash mismatch.' }
    }
}
$lines = foreach ($item in $source.GetEnumerator()) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $portable $item.Key) -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $($item.Key)"
}
[IO.File]::WriteAllText((Join-Path $portable 'SHA256SUMS.txt'), ($lines -join "`n") + "`n", [Text.UTF8Encoding]::new($false))
Compress-Archive -LiteralPath $portable -DestinationPath $zip -CompressionLevel Optimal -ErrorAction Stop
Write-Output "PORTABLE=$portable"
Write-Output "ZIP=$zip"
