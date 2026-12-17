$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
. (Join-Path $PSScriptRoot 'servo-release.ps1')
$release = Get-ServoRelease $root
$source = 'https://github.com/servo/servo.git'
if (!(Test-Path -LiteralPath $repo)) {
    New-Item -ItemType Directory -Force (Split-Path $repo) | Out-Null
    git clone -c core.longpaths=true --no-checkout --depth=1 --branch $release.Tag $source $repo
    if ($LASTEXITCODE) { throw 'Servo release clone failed' }
} else {
    Assert-CleanServo $repo
    $tag = "refs/tags/$($release.Tag)"
    git -C $repo fetch --depth=1 --no-tags $source "${tag}:${tag}"
    if ($LASTEXITCODE) { throw 'Servo tag fetch failed' }
}
$commit = git -C $repo rev-parse --verify "refs/tags/$($release.Tag)^{commit}"
if ($LASTEXITCODE -or $commit -cne $release.Revision) { throw 'Refusing to check out an unexpected Servo commit' }
git -C $repo checkout --detach $commit
if ($LASTEXITCODE) { throw 'Servo checkout failed' }
Assert-ServoRelease $repo $release
Write-Host "Servo $($release.Tag) ($commit)"
