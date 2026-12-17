[CmdletBinding()]
param([switch]$Latest, [switch]$Test)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
. (Join-Path $PSScriptRoot 'servo-release.ps1')
$release = Get-ServoRelease $root
Assert-ServoRelease $repo $release
Write-Host "Clean Servo $($release.Tag) at $($release.Revision)"

if ($Latest) {
    $published = Invoke-RestMethod -Uri 'https://api.github.com/repos/servo/servo/releases/latest' -TimeoutSec 30
    if ($published.tag_name -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Unexpected Servo release tag' }
    Write-Host "Latest official release $($published.tag_name)"
    if ($published.tag_name -cne $release.Tag) {
        Write-Warning 'Review the new release before changing either pin. See docs/BUILD.md.'
    }
}

if ($Test) {
    & (Join-Path $PSScriptRoot 'desktop.ps1') build
    $python = Join-Path $repo '.venv/Scripts/python.exe'
    $harness = Join-Path $PSScriptRoot 'smoke-desktop.py'
    $checks = [ordered]@{
        'Runtime' = @('--tls', '--profile-recovery', '--profile-deletion', '--media')
        'Attachments' = @('--attachments')
        'Native navigation and rendering' = @('--native-navigation')
    }
    $failures = @()
    foreach ($name in $checks.Keys) {
        $options = $checks[$name]
        Write-Host "Checking $name"
        & $python -B $harness @options
        if ($LASTEXITCODE) { $failures += $name }
    }
    Assert-ServoRelease $repo $release
    if ($failures.Count) { throw "Failed compatibility checks ($($failures -join ', '))" }
}
