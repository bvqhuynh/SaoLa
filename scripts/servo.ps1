param([Parameter(Mandatory=$true)][ValidateSet('bootstrap','build','run')][string]$Action)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
. (Join-Path $PSScriptRoot 'servo-release.ps1')
$release = Get-ServoRelease $root
Assert-ServoRelease $repo $release

Push-Location $repo
try {
    switch ($Action) {
        'bootstrap' { cmd.exe /d /c 'mach bootstrap' }
        'build' { cmd.exe /d /c 'mach build -d' }
        'run' { cmd.exe /d /c 'mach run -d -- about:blank' }
    }
    if ($LASTEXITCODE -ne 0) { throw "Servo $Action failed: $LASTEXITCODE" }
} finally { Pop-Location }
