# Builds a release and installs it to C:\soft\ApiTester, then creates a desktop shortcut.
# User data stays in %LOCALAPPDATA%\ApiTester and is not touched. A running copy is renamed
# to *.old so the new one can be copied; restart it to use the new version.
# Usage: ./scripts/publish.ps1 [-Target <dir>] [-SkipBuild] [-NoShortcut]
param(
    [string]$Target = 'C:\soft\ApiTester',
    [switch]$SkipBuild,
    [switch]$NoShortcut
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exeName = 'api-tester.exe'
$shortcutName = 'API Tester.lnk'

if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'build.ps1') -Release
    if ($LASTEXITCODE) { throw 'build failed' }
}
$source = Join-Path $root "target\release\$exeName"
if (-not (Test-Path -LiteralPath $source)) { throw "$source not found; build first" }

New-Item -ItemType Directory -Force -Path $Target | Out-Null
$installed = Join-Path $Target $exeName
Get-ChildItem -Path $Target -Filter '*.old' -File -ErrorAction SilentlyContinue |
    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }

$running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed })
if (Test-Path -LiteralPath $installed) {
    if ((Get-FileHash -LiteralPath $source).Hash -eq (Get-FileHash -LiteralPath $installed).Hash) {
        Write-Host "Already up to date: $installed"
    } else {
        # A running executable cannot be overwritten, but it can be renamed.
        $old = "$installed.$([DateTime]::Now.Ticks).old"
        Move-Item -LiteralPath $installed -Destination $old
        Copy-Item -LiteralPath $source -Destination $installed
        Write-Host "Updated $installed"
        if ($running.Count) { Write-Host 'API Tester is running; restart it to use the new version.' }
    }
} else {
    Copy-Item -LiteralPath $source -Destination $installed
    Write-Host "Installed $installed"
}

if (-not $NoShortcut) {
    $desktop = [Environment]::GetFolderPath('Desktop')
    $path = Join-Path $desktop $shortcutName
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($path)
    $shortcut.TargetPath = $installed
    $shortcut.WorkingDirectory = $Target
    $shortcut.IconLocation = "$installed,0"
    $shortcut.Description = 'Debug HTTP requests and run simple API tests'
    $shortcut.Save()
    Write-Host "Shortcut: $path"
}
