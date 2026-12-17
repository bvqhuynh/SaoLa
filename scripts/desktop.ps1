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
. (Join-Path $PSScriptRoot 'servo-release.ps1')
$release = Get-ServoRelease $root
Assert-ServoRelease $repo $release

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
