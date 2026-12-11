$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
$pin = Join-Path $root 'servo-revision.txt'
if (!(Test-Path $repo)) {
    New-Item -ItemType Directory -Force (Split-Path $repo) | Out-Null
    git clone https://github.com/servo/servo.git $repo
    if ($LASTEXITCODE -ne 0) { throw 'Servo clone failed' }
}
if (!(Test-Path (Join-Path $repo '.git'))) { throw 'Expected Servo Git checkout' }
$dirty = git -C $repo status --porcelain
if ($LASTEXITCODE -ne 0 -or $dirty) { throw 'Servo checkout is not clean or cannot be inspected' }
if (Test-Path $pin) {
    $rev = (Get-Content $pin -Raw).Trim()
    if ($rev -notmatch '^[0-9a-f]{40}$') { throw 'Invalid revision pin' }
    git -C $repo fetch origin $rev
    if ($LASTEXITCODE -ne 0) { throw 'Servo fetch failed' }
    git -C $repo checkout --detach $rev
    if ($LASTEXITCODE -ne 0) { throw 'Servo checkout failed' }
} else {
    $rev = (git -C $repo rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $rev -notmatch '^[0-9a-f]{40}$') { throw 'Cannot resolve revision' }
    Set-Content -Path $pin -Value $rev -Encoding ascii
}
Write-Host "Servo revision: $rev"
