param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('build', 'check', 'clippy', 'run', 'stage', 'test')]
    [string]$Action,

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Arguments
)

$ErrorActionPreference = 'Stop'
$stageBuild = $Action -eq 'stage'
if ($stageBuild) {
    if ($Arguments) { throw 'The stage action builds the default debug profile' }
    $Action = 'build'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repo = Join-Path $root 'vendor/servo'
$pin = (Get-Content -LiteralPath (Join-Path $root 'servo-revision.txt') -Raw).Trim()
if (!(Test-Path -LiteralPath (Join-Path $repo '.git'))) {
    throw 'Fetch the pinned Servo checkout before building SaoLa desktop'
}
$actual = git -C $repo rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $actual -ne $pin) {
    throw 'Servo checkout does not match servo-revision.txt'
}
$patch = Join-Path $root 'patches/servo/attachment-navigation.patch'
$expectedPatch = (Get-Content -LiteralPath $patch) -join "`n"
function Get-ServoDiff {
    $diff = git -C $repo -c core.safecrlf=false diff --binary --full-index --no-ext-diff --no-textconv --no-color --no-renames --src-prefix=a/ --dst-prefix=b/ --unified=3 --diff-algorithm=myers --no-indent-heuristic HEAD --
    if ($LASTEXITCODE -ne 0) { throw 'Could not verify the Servo source patch' }
    return $diff -join "`n"
}

$servoDiff = Get-ServoDiff
if (!$servoDiff) {
    git -C $repo apply -- $patch
    if ($LASTEXITCODE -ne 0) { throw 'Could not apply the SaoLa attachment patch to Servo' }
    $servoDiff = Get-ServoDiff
}
if ($servoDiff -cne $expectedPatch) {
    throw 'The tracked Servo source must match the pinned checkout plus the SaoLa attachment patch'
}

$manifest = Join-Path $root 'desktop/Cargo.toml'
$sqlite = Join-Path $PSScriptRoot 'desktop_sqlite.py'
$libclang = $env:LIBCLANG_PATH
Push-Location $repo
try {
    if (!$libclang) {
        $env:LIBCLANG_PATH = Split-Path -Parent (Get-Command clang-cl.exe -ErrorAction Stop).Source
    }
    uv run --frozen python mach exec --media-stack gstreamer -- .\.venv\Scripts\python.exe $sqlite cargo $Action --manifest-path $manifest --locked @Arguments
    if ($LASTEXITCODE -ne 0) { throw "SaoLa desktop $Action failed: $LASTEXITCODE" }
    if ($stageBuild) {
        $stageScript = Join-Path $PSScriptRoot 'stage-desktop.py'
        uv run --frozen python mach exec --media-stack gstreamer -- .\.venv\Scripts\python.exe $stageScript
        if ($LASTEXITCODE -ne 0) { throw "SaoLa desktop staging failed: $LASTEXITCODE" }
    }
} finally {
    $env:LIBCLANG_PATH = $libclang
    Pop-Location
}
