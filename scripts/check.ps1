$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $checks = @('fmt', 'clippy', 'test', 'build')
    foreach ($check in $checks) {
        switch ($check) {
            'fmt' { cargo fmt --all -- --check }
            'clippy' { cargo clippy --workspace --all-targets --locked -- -D warnings }
            'test' { cargo test --workspace --locked }
            'build' { cargo build --workspace --locked }
        }
        if ($LASTEXITCODE -ne 0) { throw "cargo $check failed: $LASTEXITCODE" }
    }
} finally { Pop-Location }
