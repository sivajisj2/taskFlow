[CmdletBinding()]
param(
    [string]$DatabaseUrl,
    [string]$GnuBin
)

$ErrorActionPreference = 'Stop'
$overrides = @{}

if ($DatabaseUrl) {
    $overrides['DATABASE_URL'] = $DatabaseUrl
}

if ($GnuBin) {
    $compilerDirectory = (Resolve-Path -LiteralPath $GnuBin).Path
    if (!(Test-Path -LiteralPath (Join-Path $compilerDirectory 'gcc.exe') -PathType Leaf)) {
        throw 'GnuBin must point to the directory containing gcc.exe.'
    }
    $overrides['PATH'] = $compilerDirectory + ';' + $env:PATH
    $overrides['RUSTUP_TOOLCHAIN'] = 'stable-x86_64-pc-windows-gnu'
    $overrides['CC'] = 'gcc'
    $overrides['RUSTFLAGS'] = '-C link-self-contained=yes'
}

$previous = @{}
$backend = Join-Path (Split-Path -Parent $PSScriptRoot) 'backend'
Push-Location -LiteralPath $backend
try {
    foreach ($name in $overrides.Keys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $overrides[$name], 'Process')
    }
    & cargo run
    exit $LASTEXITCODE
} finally {
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
    Pop-Location
}
