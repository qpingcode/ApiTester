# Builds the web UI and the Rust binary inside a Visual Studio developer environment.
# Usage: ./scripts/build.ps1 [-Release] [-SkipWeb] [-Test]
param(
    [switch]$Release,
    [switch]$SkipWeb,
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'dev-environment.ps1')
Enter-DeveloperEnvironment

if (-not $SkipWeb) {
    Push-Location (Join-Path $root 'web')
    try {
        if (-not (Test-Path node_modules)) { npm install; if ($LASTEXITCODE) { exit $LASTEXITCODE } }
        npm run build; if ($LASTEXITCODE) { exit $LASTEXITCODE }
    } finally { Pop-Location }
}

Push-Location $root
try {
    $profileArgs = @(if ($Release) { '--release' })
    if ($Test) { cargo test @profileArgs; if ($LASTEXITCODE) { exit $LASTEXITCODE } }
    cargo build @profileArgs; if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally { Pop-Location }
