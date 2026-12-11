param([Parameter(Mandatory=$true)][ValidateSet('bootstrap','build','run')][string]$Action)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
$pin = Join-Path $root 'servo-revision.txt'
if (!(Test-Path $pin) -or !(Test-Path $repo)) { throw 'Run fetch-servo.ps1 first' }
$expected = (Get-Content $pin -Raw).Trim()
$actual = (git -C $repo rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $actual -ne $expected) { throw 'Servo revision mismatch' }
Push-Location $repo
try {
    switch ($Action) {
        'bootstrap' { cmd.exe /d /c 'mach bootstrap' }
        'build' { cmd.exe /d /c 'mach build -d' }
        'run' { cmd.exe /d /c 'mach run -d -- about:blank' }
    }
    if ($LASTEXITCODE -ne 0) { throw "Servo $Action failed: $LASTEXITCODE" }
} finally { Pop-Location }
