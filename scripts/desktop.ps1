[CmdletBinding(PositionalBinding = $false)]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet('build', 'check', 'clippy', 'run', 'stage', 'test')]
    [string]$Action,

    [string]$GStreamerRuntime,

    [string]$ReferenceStage,

    [switch]$StrictMediaShutdown,

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$Arguments
)

$ErrorActionPreference = 'Stop'
$stageBuild = $Action -eq 'stage'
$stageArguments = @()
if ($GStreamerRuntime) {
    if (!$stageBuild) { throw '-GStreamerRuntime is supported by the stage action' }
    $runtime = Get-Item -LiteralPath $GStreamerRuntime
    if (!$runtime.PSIsContainer) { throw 'Specify a GStreamer SDK directory' }
    $stageArguments = @('--gstreamer-runtime', $runtime.FullName)
}
if ($ReferenceStage) {
    if (!$stageBuild -or !$GStreamerRuntime) { throw '-ReferenceStage requires stage -GStreamerRuntime' }
    $reference = Get-Item -LiteralPath $ReferenceStage
    if (!$reference.PSIsContainer) { throw 'Specify a reference stage directory' }
    $stageArguments += @('--reference-stage', $reference.FullName)
}
if ($StrictMediaShutdown) {
    if (!$stageBuild) { throw '-StrictMediaShutdown is supported by the stage action' }
    $stageArguments += '--strict-media-shutdown'
}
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
$securityPatch = Join-Path $root 'patches/servo/document-security.patch'
$attachmentDiff = (Get-Content -LiteralPath $patch) -join "`n"
function Get-ServoDiff {
    param([switch]$Cached)
    $options = @()
    if ($Cached) { $options += '--cached' }
    $diff = git -C $repo -c core.safecrlf=false diff @options --binary --full-index --no-ext-diff --no-textconv --no-color --no-renames --src-prefix=a/ --dst-prefix=b/ --unified=3 --diff-algorithm=myers --no-indent-heuristic HEAD --
    if ($LASTEXITCODE -ne 0) { throw 'Could not verify the Servo source patch' }
    return $diff -join "`n"
}

# The two patches overlap in several files. Compare their combined diff using
# an isolated index so the developer's staging area stays intact.
function Get-ExpectedServoDiff {
    $previousIndex = $env:GIT_INDEX_FILE
    $index = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
    try {
        $env:GIT_INDEX_FILE = $index
        git -C $repo read-tree HEAD
        if ($LASTEXITCODE) { throw 'Could not load the pinned Servo tree' }
        git -C $repo apply --cached -- $patch $securityPatch
        if ($LASTEXITCODE) { throw 'The SaoLa patches do not match the pinned Servo tree' }
        return Get-ServoDiff -Cached
    } finally {
        $env:GIT_INDEX_FILE = $previousIndex
        if (Test-Path -LiteralPath $index) { Remove-Item -LiteralPath $index }
    }
}

$expectedPatch = Get-ExpectedServoDiff
$servoDiff = Get-ServoDiff
if (!$servoDiff -or $servoDiff -ceq $attachmentDiff) {
    $pending = @($securityPatch)
    if (!$servoDiff) { $pending = @($patch, $securityPatch) }
    git -C $repo apply -- @pending
    if ($LASTEXITCODE -ne 0) { throw 'Could not apply the SaoLa patches to Servo' }
    $servoDiff = Get-ServoDiff
}
if ($servoDiff -cne $expectedPatch) {
    throw 'The tracked Servo source must match the pinned checkout plus the SaoLa patches'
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
        uv run --frozen python mach exec --media-stack gstreamer -- .\.venv\Scripts\python.exe -B $stageScript @stageArguments
        if ($LASTEXITCODE -ne 0) { throw "SaoLa desktop staging failed: $LASTEXITCODE" }
    }
} finally {
    $env:LIBCLANG_PATH = $libclang
    Pop-Location
}
