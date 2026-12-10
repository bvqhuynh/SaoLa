# Build and verify SaoLa

Run the workspace checks from the root of a SaoLa checkout with Git and rustup installed.

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
```

On Windows, `scripts/check.ps1` runs the same checks. For native Servo builds on other platforms, follow the [Servo platform build guides](https://book.servo.org/building/building.html).

## Windows x64 prerequisites

- Install Git, rustup, uv, and WinGet.
- Use Visual Studio Installer to install the current MSVC v143 C++ x64/x86 tools, C++ ATL, and a supported Windows SDK. See the [Servo Windows prerequisites](https://book.servo.org/building/windows.html).
- Keep the project revision in [servo-revision.txt](../servo-revision.txt). The Servo checkout declares its Rust toolchain in `rust-toolchain.toml` and its Python version in `.python-version`. The upstream `mach` wrapper uses uv to prepare Python dependencies.

## Build and run the pinned Servo shell

From the SaoLa root, run the fetch script to prepare `vendor/servo` at the pinned revision.

```powershell
.\scripts\fetch-servo.ps1
```

For a fresh checkout on a system that restricts local PowerShell scripts, Git can fetch the same pin directly. Run this sequence when `vendor/servo` is absent.

```powershell
$servoRevision = (Get-Content .\servo-revision.txt -Raw).Trim()
git init vendor/servo
git -C vendor/servo config core.longpaths true
git -C vendor/servo remote add origin https://github.com/servo/servo.git
git -C vendor/servo fetch --depth 1 origin $servoRevision
git -C vendor/servo checkout --detach FETCH_HEAD
git -C vendor/servo rev-parse HEAD
```

Check that `HEAD` matches `servo-revision.txt`. Run bootstrap from the Servo checkout. It installs native dependencies, including LLVM, CMake, Ninja, and GStreamer, and may require administrator approval. `--skip-lints` omits optional lint-tool installation for the build and smoke test.

```powershell
Set-Location vendor/servo
.\mach.bat bootstrap --skip-lints
```

Open a new terminal after setup to pick up `PATH` changes. From the SaoLa root, enter the Servo checkout again and build and launch upstream servoshell.

```powershell
Set-Location vendor/servo
.\mach.bat build -d
.\mach.bat run -d -- --temporary-storage about:blank
```

If `lld-link` or `clang-cl` is missing, check that the LLVM bin directory is on `PATH`. If the linker reports an undefined C++ standard-library symbol such as `__std_search_1`, update the MSVC tools through Visual Studio Installer. See the [Servo troubleshooting guide](https://book.servo.org/building/windows.html#troubleshooting).

For a build that runs short on memory, use `$env:CARGO_BUILD_JOBS = '1'` to build serially. Set `$env:CARGO_PROFILE_DEV_DEBUG = '0'` in that terminal if debug symbols are unnecessary.

## Smoke test local HTML rendering

From the SaoLa root, start the fixture server with an available Python 3 executable. The example uses port `8765`. If that port is occupied, use another port in both commands.

```powershell
python -m http.server 8765 --bind 127.0.0.1 --directory tests/fixtures/m0
```

In a second terminal at the SaoLa root, run the native shell against the fixture.

```powershell
New-Item -ItemType Directory -Path .saola -Force | Out-Null
Set-Location vendor/servo
.\mach.bat run -d -- --temporary-storage --hard-fail --exit --output ../../.saola/m0-fixture.png http://127.0.0.1:8765/index.html
```

Verify that the fixture request returns HTTP 200, servoshell exits successfully, and `.saola/m0-fixture.png` shows the fixture heading on a green background. JavaScript sets the green background after the page loads. Stop the fixture server when finished.

Keep the pinned revision and fixture in Git. The Servo checkout under `vendor/servo`, build outputs under `target`, and local artifacts under `.saola` are ignored. A fresh checkout recreates those directories as needed.
