[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$Kit,
    [Parameter(Mandatory)]
    [ValidatePattern('^[0-9a-fA-F]{64}$')]
    [string]$ManifestSha256,
    [Parameter(Mandatory)]
    [ValidateSet('staged', 'replaced', 'settings-staged', 'settings-replaced', 'deleting', 'deleted')]
    [string]$Case,
    [Parameter(Mandatory)]
    [ValidateSet('prepare', 'hold', 'verify')]
    [string]$Step,
    [string]$Checkpoint
)

$ErrorActionPreference = 'Stop'
$Case = $Case.ToLowerInvariant()
$Step = $Step.ToLowerInvariant()
$folder = Get-Item -LiteralPath $Kit
if (!$folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Use the original test kit in a regular directory'
}
$manifestPath = Join-Path $folder.FullName 'recovery-manifest.json'
if ((Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash -ne $ManifestSha256) {
    throw 'Recovery manifest digest mismatch'
}
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$expected = @{}
foreach ($entry in $manifest.files.PSObject.Properties) {
    if ($entry.Name -match '\.(exe|dll)$') { $expected.Add($entry.Name, $entry.Value) }
}
if (!$expected.ContainsKey('recovery.exe')) { throw 'Missing recovery executable in manifest' }
foreach ($file in Get-ChildItem -LiteralPath $folder.FullName -Force) {
    if ($file.Name -notmatch '\.(exe|dll)$') { continue }
    if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        !$expected.ContainsKey($file.Name) -or
        (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $expected[$file.Name]) {
        throw "Unexpected or changed binary in recovery kit: $($file.Name)"
    }
    $expected.Remove($file.Name)
}
if ($expected.Count) { throw 'Recovery kit is missing binaries' }

# Bind a run to one kit and one guest boot before touching any profile data.
# No disk activity from this runner is needed after the test reaches its checkpoint.
$marker = Join-Path (Get-Location).Path "saola-recovery-$Case.hold.json"
if ($Step -ne 'prepare') {
    $profilePath = Join-Path (Get-Location).Path "saola-recovery-$Case"
    if (!(Test-Path -LiteralPath $profilePath -PathType Container)) {
        throw 'Prepare the synthetic profile in this directory first'
    }
    $boot = (Get-CimInstance Win32_OperatingSystem -Property LastBootUpTime).LastBootUpTime
    if ($boot -isnot [datetime]) { throw 'Could not determine the guest boot time' }
    $bootId = $boot.ToUniversalTime().Ticks.ToString()
    if ($Step -eq 'hold') {
        $ticket = [guid]::NewGuid().ToString('N').Substring(0, 12)
        $state = @{ case = $Case; kit = $ManifestSha256; boot = $bootId; ticket = $ticket } | ConvertTo-Json -Compress
        $stream = [IO.File]::Open($marker, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes($state)
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush($true)
        } finally {
            $stream.Dispose()
        }
    } else {
        $state = Get-Content -LiteralPath $marker -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($state.case -ne $Case -or $state.kit -ne $ManifestSha256 -or $state.boot -notmatch '^[0-9]+$') {
            throw 'Missing or mismatched guest checkpoint record'
        }
        if ($Checkpoint -notmatch '^[0-9a-fA-F]{12}$' -or $state.ticket -ne $Checkpoint) {
            throw 'Provide the checkpoint code observed on the guest console'
        }
        if ($state.boot -eq $bootId) { throw 'The guest has not restarted since the hold step' }
    }
}

$oldCase = $env:SAOLA_RECOVERY_CASE
$oldStep = $env:SAOLA_RECOVERY_STEP
try {
    $env:SAOLA_RECOVERY_CASE = $Case
    $env:SAOLA_RECOVERY_STEP = $Step
    $binary = Join-Path $folder.FullName 'recovery.exe'
    $test = 'profile::recovery::profile_recovery_checkpoints'
    if ($Step -eq 'hold') {
        & $binary --exact $test --nocapture | ForEach-Object {
            if ($_.EndsWith("SaoLa guest checkpoint reached: $Case")) {
                Write-Output "Checkpoint $Case reached. Record code $ticket outside the guest."
            } else {
                Write-Output $_
            }
        }
        throw 'The checkpoint process exited before the guest lost power'
    }
    $output = & $binary --exact $test --nocapture
    $output
    if ($LASTEXITCODE -ne 0 -or !($output -match '^test result: ok\. 1 passed;')) {
        throw "Guest recovery $Step failed for $Case"
    }
    if ($Step -eq 'verify') {
        Write-Output 'Profile checks passed after restart. Confirm the checkpoint and power event in the hypervisor record.'
    }
} finally {
    $env:SAOLA_RECOVERY_CASE = $oldCase
    $env:SAOLA_RECOVERY_STEP = $oldStep
}
