$ErrorActionPreference = 'Stop'

$projectRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$distRoot = [System.IO.Path]::GetFullPath((Join-Path $projectRoot 'dist'))
$expectedDist = [System.IO.Path]::GetFullPath("$projectRoot\dist")
$frontendFiles = @('index.html', 'brand-data.js', 'data.js', 'storage-web.js', 'storage-tauri.js', 'storage.js', 'app.js', 'style.css')
$iconDirectories = @('assets\ui', 'assets\simple-icons\icons')
if ($distRoot -ne $expectedDist -or $distRoot -eq $projectRoot) {
    throw 'Unsafe dist path.'
}

if (Test-Path -LiteralPath $distRoot) {
    $distItem = Get-Item -LiteralPath $distRoot -Force
    if ($distItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
        throw 'Refusing to clean a linked dist directory.'
    }
    if (Get-ChildItem -LiteralPath $distRoot -Recurse -Force -Attributes ReparsePoint) {
        throw 'Refusing to clean dist while it contains links.'
    }
    $allowedDirectories = @('assets', 'assets\ui', 'assets\simple-icons', 'assets\simple-icons\icons')
    foreach ($item in Get-ChildItem -LiteralPath $distRoot -Recurse -Force) {
        $relative = $item.FullName.Substring($distRoot.Length).TrimStart('\')
        if ($item.PSIsContainer) {
            if ($relative -notin $allowedDirectories) { throw "Refusing to clean unexpected dist directory: $relative" }
        } elseif ($relative -notin $frontendFiles) {
            $iconSource = Join-Path $projectRoot $relative
            $iconParent = [System.IO.Path]::GetDirectoryName($relative)
            if ($iconParent -notin $iconDirectories -or $item.Extension -ne '.svg' -or
                -not (Test-Path -LiteralPath $iconSource -PathType Leaf)) {
                throw "Refusing to clean unexpected dist file: $relative"
            }
        }
    }
    Remove-Item -LiteralPath $distRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $distRoot | Out-Null

foreach ($name in $frontendFiles) {
    $source = Join-Path (Join-Path $projectRoot 'web') $name
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Missing frontend file: $name" }
    $item = Get-Item -LiteralPath $source -Force
    if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw "Linked source file: $name" }
    Copy-Item -LiteralPath $source -Destination (Join-Path $distRoot $name)
    if ($name -eq "index.html") {
        $htmlPath = Join-Path $distRoot $name
        $html = [IO.File]::ReadAllText($htmlPath)
        $html = $html.Replace('data-asset-root="../assets"', 'data-asset-root="./assets"')
        [IO.File]::WriteAllText($htmlPath, $html)
    }
}

# Only SVGs needed by the UI are packaged. User-provided custom icons and
# Simple Icons metadata/docs stay outside the frontend artifact.
foreach ($relative in $iconDirectories) {
    $sourceDir = Join-Path $projectRoot $relative
    if (-not (Test-Path -LiteralPath $sourceDir -PathType Container)) { throw "Missing asset directory: $relative" }
    $dirItem = Get-Item -LiteralPath $sourceDir -Force
    if ($dirItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw "Linked asset directory: $relative" }
    $targetDir = Join-Path $distRoot $relative
    New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
    foreach ($file in Get-ChildItem -LiteralPath $sourceDir -File -Filter '*.svg') {
        if ($file.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw "Linked asset file: $($file.Name)" }
        Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $targetDir $file.Name)
    }
}

$allFiles = Get-ChildItem -LiteralPath $distRoot -Recurse -File
if ($allFiles | Where-Object { $_.Extension -notin @('.html', '.js', '.css', '.svg') }) {
    throw 'Unexpected file type in dist.'
}
Write-Host "Frontend dist ready: $($allFiles.Count) whitelisted files."
