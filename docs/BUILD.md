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
- Use Visual Studio Installer to install the current MSVC v143 C++ x64/x86 tools, C++ ATL, and a supported Windows SDK. Make LLVM's `clang-cl.exe` and `llvm-lib.exe` available on `PATH`. See the [Servo Windows prerequisites](https://book.servo.org/building/windows.html).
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

## Build and run SaoLa desktop

Complete the upstream Servo build first so `mach` prepares the native environment and runtime DLLs. From the SaoLa root, run the desktop wrapper. It verifies the Servo revision, applies the [attachment navigation patch](../patches/servo/attachment-navigation.patch) to a clean checkout, and checks that the tracked diff matches that patch. It also verifies the source of a pinned SQLite amalgamation and builds a static Windows x64 library in `.saola` on the first run. SaoLa verifies the linked SQLite version before starting the engine. [SQLite source release](https://www.sqlite.org/releaselog/3_54_1.html)

```powershell
.\scripts\desktop.ps1 build
.\scripts\desktop.ps1 run
```

To return the vendor checkout to the upstream source before updating the Servo pin, reverse the tracked patch from the SaoLa root.

```powershell
git -C vendor/servo apply --reverse -- ../../patches/servo/attachment-navigation.patch
```

The default session keeps the library in memory. To keep browser data across launches, pass `--profile` with a directory of your choice. This example uses an ignored directory below the checkout. A saved profile contains browsing history, bookmarks, and Servo storage and cache data. Keep that directory private.

```powershell
$profileDirectory = Join-Path (Get-Location).Path '.saola/profile'
.\scripts\desktop.ps1 run -Arguments @('--', '--profile', $profileDirectory)
```

Open another tab with **… → New tab**, **+** after the last tab, or `Ctrl+T`. Click **×** inside a tab to close it, or press `Ctrl+W` to close the selected tab. Tabs get narrower as you open more. The strip scrolls horizontally once the tabs and **+** button exceed the window width at the minimum tab size. Use `Ctrl+L` to focus the address field, `Alt+Left` and `Alt+Right` to traverse tab history, and `F5` to reload.

Press `Ctrl+1` through `Ctrl+9` to select the tab at that position from left to right. If that position is empty, the current tab stays selected. Press `Ctrl+Tab` to move to the next tab and `Ctrl+Shift+Tab` to move to the previous tab. Both cycling shortcuts wrap at the ends of the strip.

Use **Page zoom** in the toolbar menu to adjust the active tab from 50% to 300%. Click the displayed percentage to return to 100%. The shortcuts are `Ctrl++` or `Ctrl+=` to zoom in, `Ctrl+-` to zoom out, and `Ctrl+0` to reset. Each tab keeps its own zoom during the session.

Choose **… → History**, **… → Bookmarks**, or the **Library** button to browse and filter saved pages. `Ctrl+H` opens History directly. The toolbar bookmark button and `Ctrl+D` toggle the current page's bookmark. Choose **History → Clear history…** and confirm to empty the active profile's History list. Bookmarks, tab navigation, cookies, and site data are managed separately. The toolbar menu opens **About SaoLa** for version information.

Choose **… → Settings** to change the interface theme, language, or default search engine. Changes take effect immediately. The defaults are the system theme, English, and DuckDuckGo. Enter a web address to navigate directly or submit search terms to the selected engine. Google and Bing are also available.

The address bar matches titles and URLs from the current profile. Bookmarks appear first, followed by recent history, with one entry per URL. Use Up and Down to highlight an entry, Enter or a click to open it, or Escape to dismiss the list. Matching bookmarks and visits are available with search engine suggestions turned off.

**Show search suggestions** sits below the search engine choices in Settings and is on by default. When enabled, the selected engine can fill remaining slots after a short typing pause. Enter searches for the selected search suggestion or for the text you typed when no entry is selected.

On Windows, a default session saves these preferences to `%LOCALAPPDATA%\SaoLa\settings.json` when the local app data directory is available. A session started with `--profile` saves its own `settings.json` in that profile. The default browsing history and bookmarks still use a temporary profile.

## Stage a local Windows x64 build

From the SaoLa root, run the staging action after completing the native prerequisites and upstream build above.

```powershell
.\scripts\desktop.ps1 stage
```

The action builds the browser, copies the executable and the runtime DLLs selected by Servo, and runs the HTML, TLS, attachment, and profile-recovery smoke checks from the staged directory. Those checks run with Windows system paths and the staged DLLs. On success the command prints the new directory under `.saola/stage`. Open `saola-desktop.exe` there. Keep the executable and DLLs together. `manifest.json` records the version verified by `saola-desktop.exe --version`, the Servo revision, the patch hash, and the SHA-256 of each staged file.

The staged build is for local development and testing on Windows x64. It includes the SIL Open Font License for the [bundled Noto Sans font](https://github.com/google/fonts/tree/8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5/ofl/notosans). Public packaging still requires a complete third-party notice and dependency review, licensing, and artifact signing.

## Verify the desktop build

For a scripted native smoke test, enter `vendor/servo` and run the fixture harness with Servo's Python environment. It opens SaoLa with `about:blank` and a transient loopback HTTP server, then checks the pixels from Servo's own frame captures.

```powershell
Set-Location vendor/servo
.\mach.bat exec --media-stack gstreamer .\.venv\Scripts\python.exe ../../scripts/smoke-desktop.py
```

Pass `--tls` to exercise rejection of an untrusted loopback certificate. Pass `--profile-recovery` to verify that a committed visit survives abrupt termination and that the next process can reopen the same profile. Pass `--attachments` to check attachment navigation and inline rendering with controlled responses. These checks use temporary test data.

For the native navigation test, serve `tests/fixtures/navigation` from the SaoLa root in one terminal.

```powershell
python -m http.server 8765 --bind 127.0.0.1 --directory tests/fixtures/navigation
```

In a second terminal at the SaoLa root, run the test against that fixture. The test opens its own native window and creates a temporary directory to exercise profile persistence and tab closure. It checks origin separation with `127.0.0.1` and `localhost` on the same port, verifies that the app dismisses a file-picker request, denies a simulated geolocation request, signs and verifies a message with WebCrypto P-521, and verifies Reload after a synthetic WebView crash notification.

```powershell
$env:SAOLA_NAVIGATION_FIXTURE = 'http://127.0.0.1:8765/index.html'
.\scripts\desktop.ps1 test -Arguments @('--', '--include-ignored')
```

Run Clippy for the native desktop crate with warnings treated as errors.

```powershell
.\scripts\desktop.ps1 clippy -Arguments @('--all-targets', '--no-deps', '--', '-D', 'warnings')
```
