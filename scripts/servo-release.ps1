# Shared by fetch, upstream mach and the SaoLa desktop wrapper.
function Get-ServoRelease {
    param([string]$Root)
    $tag = (Get-Content -LiteralPath (Join-Path $Root 'servo-release.txt') -Raw).Trim()
    $revision = (Get-Content -LiteralPath (Join-Path $Root 'servo-revision.txt') -Raw).Trim()
    if ($tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$' -or $revision -cnotmatch '^[0-9a-f]{40}$') {
        throw 'Expected a stable Servo release tag and a full commit ID'
    }
    return [pscustomobject]@{ Tag = $tag; Revision = $revision }
}

function Assert-CleanServo {
    param([string]$Repo)
    if (!(Test-Path -LiteralPath (Join-Path $Repo '.git'))) { throw 'Run scripts/fetch-servo.ps1 first' }
    $dirty = git -C $Repo status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -or $dirty) { throw 'Servo must be clean. Preserve local changes before switching releases.' }
}

function Assert-ServoRelease {
    param([string]$Repo, $Release)
    Assert-CleanServo $Repo
    $tagCommit = git -C $Repo rev-parse --verify "refs/tags/$($Release.Tag)^{commit}"
    if ($LASTEXITCODE -or $tagCommit -cne $Release.Revision) {
        throw 'Servo tag does not match the pinned release commit. Run scripts/fetch-servo.ps1.'
    }
    $actual = git -C $Repo rev-parse HEAD
    if ($LASTEXITCODE -or $actual -cne $Release.Revision) { throw 'Unexpected Servo HEAD. Run scripts/fetch-servo.ps1.' }
}
