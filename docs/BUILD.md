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

Complete the upstream Servo build first so `mach` prepares the native environment and runtime DLLs. From the SaoLa root, run the desktop wrapper. It verifies the Servo revision and applies the [attachment navigation patch](../patches/servo/attachment-navigation.patch) followed by the [document security patch](../patches/servo/document-security.patch). An existing checkout with just the attachment patch receives the second patch automatically. The wrapper computes the expected combined diff in a temporary Git index and rejects any other tracked changes.

The wrapper verifies the published SHA3-256 of the pinned SQLite archive and the hash of its amalgamation before building a static Windows x64 library in `.saola` on the first run. SaoLa verifies the linked SQLite version before starting the engine. [SQLite 3.55.0 source release](https://www.sqlite.org/releaselog/3_55_0.html)

```powershell
.\scripts\desktop.ps1 build
.\scripts\desktop.ps1 run
```

To return the vendor checkout to the upstream source before updating the Servo pin, reverse the patches in this order from the SaoLa root.

```powershell
git -C vendor/servo apply --reverse -- ../../patches/servo/document-security.patch
git -C vendor/servo apply --reverse -- ../../patches/servo/attachment-navigation.patch
```

The default session keeps the library in memory. To keep browser data across launches, pass `--profile` with a directory of your choice. This example uses an ignored directory below the checkout. A saved profile contains browsing history, bookmarks, and Servo storage and cache data. Keep that directory private.

```powershell
$profileDirectory = Join-Path (Get-Location).Path '.saola/profile'
.\scripts\desktop.ps1 run -Arguments @('--', '--profile', $profileDirectory)
```

### Delete a saved profile's data

Close SaoLa windows using the profile, then pass the same directory to `--delete-profile`. This permanently removes saved visits, bookmarks, preferences, site storage, and cache for that profile. The directory can be reused as a fresh profile. Other files at its top level are preserved.

```powershell
.\scripts\desktop.ps1 run -Arguments @('--', '--delete-profile', $profileDirectory)
```

Automatic deletion is available for profiles initialized by this build in a new or empty directory. Existing unmarked profiles remain available through `--profile`. Use a regular directory for the profile root and regular files and directories for its managed entries. Windows junctions at those locations prevent startup. If deletion is interrupted, run the same command again before reopening the profile.

### Browse in the desktop window

Open another tab with **… → New tab**, **+** after the last tab, or `Ctrl+T`. Click **×** inside a tab to close it, or press `Ctrl+W` to close the selected tab. Tabs get narrower as you open more. The strip scrolls horizontally once the tabs and **+** button exceed the window width at the minimum tab size. Use `Ctrl+L` to focus the address field, `Alt+Left` and `Alt+Right` to traverse tab history, and `F5` to reload.

Press `Ctrl+1` through `Ctrl+9` to select the tab at that position from left to right. If that position is empty, the current tab stays selected. Press `Ctrl+Tab` to move to the next tab and `Ctrl+Shift+Tab` to move to the previous tab. Both cycling shortcuts wrap at the ends of the strip.

Right-click a tab for **Duplicate tab**, **Copy address**, and **Close tab**. A duplicate loads the original tab's committed web address in a fresh WebView immediately to its right at the same zoom level. Blank tabs offer **Close tab**.

Choose **… → Reopen closed tab** or press `Ctrl+Shift+T` to reopen the most recently closed tab with a committed web address. SaoLa loads that address in a fresh WebView and restores the previous zoom and tab position when available. The last 16 closed web tabs are available during the current session. Clearing history also empties this list.

Use **Page zoom** in the toolbar menu to adjust the active tab from 50% to 300%. Click the displayed percentage to return to 100%. The shortcuts are `Ctrl++` or `Ctrl+=` to zoom in, `Ctrl+-` to zoom out, and `Ctrl+0` to reset. Each tab keeps its own zoom during the session.

Choose **… → History**, **… → Bookmarks**, or the **Library** button to browse and filter saved pages. `Ctrl+H` opens History directly. The toolbar bookmark button and `Ctrl+D` toggle the current page's bookmark. Click **×** beside a history entry to remove that address and its matching closed tabs immediately. Choose **History → Clear history…** and confirm to empty the active profile's History list. Bookmarks, tab navigation, cookies, and site data are managed separately. The toolbar menu opens **About SaoLa** for version information.

Click **HTTP** or **HTTPS** beside the address field to open **Site information** for the active web tab. The popup shows the committed origin and explains the address protocol and permission policy. On HTTPS, select the SHA-256 certificate fingerprint to copy it when available. A warning appears when Servo reports blocking mixed content for the page. Press Escape or click outside to dismiss the popup.

Choose **… → Settings** to change the interface theme, language, or default search engine. Changes take effect immediately. The defaults are the system theme, English, and DuckDuckGo. Enter a web address to navigate directly or submit search terms to the selected engine. Google and Bing are also available.

The address bar matches titles and URLs from the current profile. Bookmarks appear first, followed by recent history, with one entry per URL. Use Up and Down to highlight an entry, Enter or a click to open it, or Escape to dismiss the list. Matching bookmarks and visits are available with search engine suggestions turned off.

**Show search suggestions** sits below the search engine choices in Settings. It starts off for profiles with no saved choice. When enabled, SaoLa sends eligible search text to the selected engine after a short typing pause. Enter submits the selected search suggestion or the text you typed when no entry is selected.

Turn off **Save browsing history** to pause new entries in History and discard the list of tabs available to reopen. Manage previous visits with **History → Clear history…**. The history setting applies to the Library and closed-tab list. Servo manages cookies, cache, site storage, and Back and Forward navigation separately.

If SaoLa cannot read an existing settings file, it pauses history recording and remote suggestions. Opening a page leaves the unreadable file and saved Library intact. To recover the original choices, close the browser and restore the file from a trusted copy. Changing a setting replaces the damaged file on a successful save.

On Windows, a default session saves these preferences to `%LOCALAPPDATA%\SaoLa\settings.json` when the local app data directory is available. A session started with `--profile` saves its own `settings.json` in that profile. The default browsing history and bookmarks still use a temporary profile.

## Stage a local Windows x64 build

From the SaoLa root, run the staging action after completing the native prerequisites and upstream build above.

```powershell
.\scripts\desktop.ps1 stage
```

The action builds the browser, copies the executable and runtime DLLs, and verifies HTML rendering, TLS rejection, attachment handling, profile recovery, profile deletion, and decoding of WAV, AAC, Vorbis, H.264, and VP9. It copies GStreamer binaries and license notices directly from the SDK selected by Servo. Each executable and DLL must have a Windows x64 PE header. The smoke checks run with Windows system paths and the staged DLLs.

On success the command prints the new directory under `.saola/stage`. Open `saola-desktop.exe` there. Keep the executable and DLLs together. `manifest.json` records the version verified by `saola-desktop.exe --version`, the Servo revision, both patch hashes, the GStreamer SDK version, the component group of every native binary, and the SHA-256 of each staged file. `native_runtime.media_file_versions` records the file and product versions advertised in the media DLLs that contain Windows version resources. The manifest uses paths relative to the staged directory, including paths under `GStreamer-licenses`.

After transferring the directory, run the verifier with Python 3.11 or later. It checks every listed file and the Windows x64 headers, rejects unexpected files and linked entries, and can require the strict media validation recorded in the manifest. Use the manifest SHA-256 printed on the staging machine as the expected value. Obtain that hash separately from the transferred files when checking their integrity.

```powershell
python .\scripts\stage_manifest.py $stagedDirectory --manifest-sha256 $expectedHash
python .\scripts\stage_manifest.py $stagedDirectory --manifest-sha256 $expectedHash --require-strict-media-shutdown
```

When the matching SaoLa checkout is available, add `--check-project` to compare the recorded desktop version, pinned Servo revision and both patch hashes with that checkout. This works before fetching Servo. Keep using the separately obtained manifest digest to check the transferred files. Project metadata alone cannot authenticate a build.

The staged build is for local development and testing on Windows x64. It includes the SIL Open Font License for the [bundled Noto Sans font](https://github.com/google/fonts/tree/8b0a1d0f5983c89bc2b93f1b5fb55f9e252744b5/ofl/notosans). Public packaging still requires a complete third-party notice and dependency review, licensing, and artifact signing.

To qualify an alternate runtime, pass the root of an extracted Windows x64 GStreamer SDK to `-GStreamerRuntime`. The SDK must include `bin`, `lib/gstreamer-1.0`, `lib/pkgconfig/gstreamer-1.0.pc`, and `share/licenses`.

```powershell
.\scripts\desktop.ps1 stage -GStreamerRuntime $sdkDirectory
```

This builds with the usual Servo toolchain and tests the existing binary with the alternate runtime. Staging uses LLVM to follow the PE imports of the executable and Servo's allowed plugins. It rejects a missing DLL or a required name or ordinal absent from the selected DLL's export table. When an import requires `vcruntime140_1.dll`, the SDK must supply it even if the build machine has a system copy. When rebuilding a library with ordinal imports, verify that each imported ordinal still names the same function. Windows system imports are resolved by Windows during the smoke checks. The manifest marks this runtime as `alternate-runtime`.

When replacing DLLs in a tested runtime, pass the previous package directory as `-ReferenceStage`. Staging verifies the reference manifest, then compares ordinal mappings for byte-identical importing binaries. It rejects a changed mapping and records the reference manifest hash and the number of comparable imports checked. Exports with no recorded name or forwarding target still receive the ordinary presence check.

```powershell
.\scripts\desktop.ps1 stage -GStreamerRuntime $sdkDirectory -ReferenceStage $previousStage -StrictMediaShutdown
```

Add `-StrictMediaShutdown` when qualifying a candidate media runtime. This makes a GLib critical in any media capture fail staging, including a diagnostic emitted after a frame was successfully decoded. A successful strict run records `validation.strict_media_shutdown` as `true` in `manifest.json`. The pinned Servo bootstrap runtime fails this check during media shutdown.

```powershell
.\scripts\desktop.ps1 stage -GStreamerRuntime $sdkDirectory -StrictMediaShutdown
```

The local 1.28.10 experiment built the upstream `gstreamer`, `gst-plugins-base`, `gst-plugins-good`, `gst-plugins-bad`, and `gst-libav` source modules for Windows x64. Verify each source archive against the SHA-256 published alongside it. Build in that order with Meson and MSVC using the shared release CRT and a common SDK prefix. Configure the base module with `-Dgl=enabled -Dgl_platform=wgl -Dgl_winsys=win32 -Dgl_api=opengl`. Configure the good module with `-Dvpx=enabled -Dudp=enabled`. Before configuring bad, build libnice 0.1.24 with GStreamer and OpenSSL enabled. Set `PKG_CONFIG_LIBDIR` to search the local SDK and verified dependency overlays before the bootstrap SDK. This keeps GStreamer and security-library headers and import libraries consistent with their selected versions. See the [security review](SECURITY.md#dependency-review) for the tested versions and the remaining release requirements.

Run the GLib `gobject-query.py` test with UTF-8 enabled for the Meson process so its Python runner can report the Unicode tree output. For the SDK metadata check, use a Windows `pkg-config.exe` with `PKG_CONFIG_PATH` set to the build's `meson-private` directory and `PKG_CONFIG_LIBDIR` limited to the matching dependency directories. Compare `prefix`, `datadir`, `gobject_query`, `glib_mkenums`, and `glib_valgrind_suppressions` as normalized Windows paths.

```powershell
$env:PYTHONUTF8 = '1'
$env:PYTHONIOENCODING = 'utf-8'
meson test -C $glibBuildDirectory --no-rebuild --suite failing 'glib:gobject-query.py'
```

### Windows media candidate inputs

The [input map](../scripts/windows-media-inputs.toml) lists the original output tree for each media DLL and the upstream source of each packaged notice, including libvpx's license and patent files. Keep the build outputs separate from the assembled SDK. Set `$mediaBuildRoot` to the common parent of the GStreamer, FFmpeg and OpenSSL build trees. Run this additional check on the build machine for the 1.28.10 candidate.

```powershell
python -B scripts/stage_manifest.py $stagedDirectory --manifest-sha256 $expectedHash --require-strict-media-shutdown --media-inputs $mediaBuildRoot
```

The check rejects missing or unmapped media DLLs and notices and compares their SHA-256 hashes to the original files. Review changes to this map alongside component upgrades. Verify the input archives independently and review static dependencies and distribution terms separately.

These are the archive hashes used in the Windows x64 experiment. Verify a fresh download against its upstream release metadata. The libvpx build used release commit `6df3ec34557879fff673706f4a1d9fbd0f3a6f0e`. Apply Cerbero's proxy-libintl compatibility patch and preserve Theora's upstream Windows export definitions when rebuilding those DLLs. [GStreamer source downloads](https://gstreamer.freedesktop.org/src/) · [Xiph source downloads](https://xiph.org/downloads/) · [Native dependency sources](SECURITY.md#dependency-review)

| Archive or patch | SHA-256 |
| --- | --- |
| `gstreamer-1.28.10.tar.xz` | `041320e1889a998af84084546dbc4028d977727c4b9e247e67b6716dc0e597f8` |
| `gst-plugins-base-1.28.10.tar.xz` | `b8794b37bf24ab961444a32e4584d80718ef46f6172b5894a1cff472703520ab` |
| `gst-plugins-good-1.28.10.tar.xz` | `1d5b4eadb355abebc73007431040802697331f50800b301369dcdbe1435ecd80` |
| `gst-plugins-bad-1.28.10.tar.xz` | `d1f977b31a955f2e4056bf76e4140aedb6514dd4ac6cf827677053b6778b37ae` |
| `gst-libav-1.28.10.tar.xz` | `0a1988dff6fee52a238544187c58a843091d054b2c93bcb559cb505153930153` |
| `openssl-3.5.10.tar.gz` | `809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03` |
| `ffmpeg-7.1.6.tar.xz` | `d1406dea139dba8b99409d78222272fe25fe30cc5dad7e11c70874f45e4ed17f` |
| `libnice-0.1.24.tar.gz` | `cfb5e8e778534f2f5b3c6f4958a1eb057c6b95c537c0f100817a537cf5d64fcc` |
| `glib-2.90.2.tar.xz` | `edf473b4f5ee70a31d2410622ee605dc4a2c8c46dbc0ec53c9abbaf3960232fd` |
| `libffi-3.8.3-x86-64bit-msvc-binaries.zip` | `c9a38225b1a217dc03ff553ae89c040049828740d68428bc092683e978aaf1ec` |
| `orc-0.4.44.tar.xz` | `4aeb97aea2b58224029dc2b23d7d064cfa990cb4fb8c4da440bcbe9c95bc5d2d` |
| `pcre2-10.49.tar.gz` | `929f0b20e62879252a15886b06c89f1edef61a363cbd5826fb041080a5e557ae` |
| `libpng-1.6.59.tar.xz` | `d80dd2a38a37f803cb9b6ac7b14bd6e74ddc3b654780a8380bdf93523fdb4389` |
| `libjpeg-turbo-3.2.1.tar.gz` | `c27ad72a68da151177929aa969ae773a2da5ac2af9ce946079314fdac8cece7f` |
| `zlib-1.4.tar.xz` | `4f11c512053d7bab8d9e9b89bde3575add3e4c50a383b42ef6cb837035fc5a7c` |
| `libogg-1.3.6.tar.xz` | `5c8253428e181840cd20d41f3ca16557a9cc04bad4a3d04cce84808677fa1061` |
| `libvorbis-1.3.7.tar.xz` | `b33cc4934322bcbf6efcbacf49e3ca01aadbea4114ec9589d1b1e9d20f72954b` |
| `libtheora-1.2.0.tar.gz` | `279327339903b544c28a92aeada7d0dcfd0397b59c2f368cc698ac56f515906e` |
| `opus-1.6.1.tar.gz` | `6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1` |
| `graphene-1.10.8.tar.gz` | `922dc109d2dc5dc56617a29bd716c79dd84db31721a8493a13a5f79109a4a4ed` |
| `proxy-libintl-0.5.tar.gz` | `f7a1cbd7579baaf575c66f9d99fb6295e9b0684a28b095967cfda17857595303` |
| `0001-Rename-symbols-for-compatibility-with-gettext.patch` | `f092707aa79910476dfe06af156908a478e38bf5daadd6757d31bb261ac00a84` |

## Verify the desktop build

For a scripted native smoke test, enter `vendor/servo` and run the fixture harness with Servo's Python environment. It opens SaoLa with `about:blank` and a transient loopback HTTP server, then checks the pixels from Servo's own frame captures.

```powershell
Set-Location vendor/servo
.\mach.bat exec --media-stack gstreamer .\.venv\Scripts\python.exe ../../scripts/smoke-desktop.py
```

Pass `--tls` to exercise rejection of an untrusted loopback certificate. Pass `--profile-recovery` to verify that a committed visit survives abrupt termination. Pass `--profile-deletion` to test deletion, preservation of an unrelated file, and reopening with empty history. Pass `--attachments` to check attachment navigation and inline rendering with controlled responses. Pass `--media` to decode a generated loopback WAV, synthetic [AAC](../tests/fixtures/m0/silence-aac.m4a) and [Vorbis](../tests/fixtures/m0/silence-vorbis.ogg) silence, and synthetic [H.264](../tests/fixtures/m0/red-h264.mp4) and [VP9](../tests/fixtures/m0/red-vp9.webm) clips. The two video checks read a red pixel from each decoded frame through a canvas and verify the frame dimensions. These checks use temporary test data.

Pass `--strict-media-shutdown` to run the same media fixtures with GLib criticals treated as fatal in the capture processes.

The AAC and Vorbis fixtures each contain eight buffers of generated mono silence. To reproduce them, run these commands from the SaoLa root with the full GStreamer SDK on `PATH`.

```powershell
gst-launch-1.0 audiotestsrc wave=silence num-buffers=8 samplesperbuffer=1024 ! 'audio/x-raw,rate=48000,channels=1' ! audioconvert ! avenc_aac ! aacparse ! mp4mux ! filesink location=tests/fixtures/m0/silence-aac.m4a
gst-launch-1.0 audiotestsrc wave=silence num-buffers=8 samplesperbuffer=1024 ! 'audio/x-raw,rate=48000,channels=1' ! audioconvert ! vorbisenc ! oggmux ! filesink location=tests/fixtures/m0/silence-vorbis.ogg
```

Each video fixture contains eight generated frames of solid red. Use the full SDK's `x264enc` and `vp9enc` encoders to generate clips with the same properties.

```powershell
gst-launch-1.0 videotestsrc pattern=red num-buffers=8 ! 'video/x-raw,format=I420,width=96,height=64,framerate=16/1' ! x264enc tune=zerolatency speed-preset=ultrafast key-int-max=1 ! h264parse ! mp4mux ! filesink location=tests/fixtures/m0/red-h264.mp4
gst-launch-1.0 videotestsrc pattern=red num-buffers=8 ! 'video/x-raw,format=I420,width=96,height=64,framerate=16/1' ! vp9enc deadline=1 ! webmmux ! filesink location=tests/fixtures/m0/red-vp9.webm
```

Use `--dtls-sdk` to check the media runtime's OpenSSL path. Pass the staged executable and the SDK matching the GStreamer runtime. The test copies the staged DLLs into a temporary directory with the SDK's `gst-launch-1.0.exe` and `gstudp.dll`. Two loopback endpoints exchange a fixed payload after completing the DTLS handshake.

```powershell
.\vendor\servo\.venv\Scripts\python.exe .\scripts\smoke-desktop.py --binary $stagedExecutable --dtls-sdk $sdkDirectory
```

For the full native navigation test, run this command from the SaoLa root in an interactive Windows session with PowerShell 7. The harness checks the supplied executable's frame captures and runs the desktop test binary against temporary HTTP and HTTPS servers.

```powershell
.\vendor\servo\.venv\Scripts\python.exe -B scripts/smoke-desktop.py --binary $stagedExecutable --native-navigation
```

Only the Windows test binary accepts the harness's temporary CA through `SAOLA_TEST_TLS_ROOT`. The harness leaves the system trust store unchanged. It compares the fingerprint with the generated server certificate, triggers a blocked HTTP fetch from HTTPS, switches tabs, navigates to HTTP, and goes Back. A second HTTPS server presents a different certificate for a cross-origin frame. The test checks the parent fingerprint and warning, then opens the frame as a top-level page. The second server must receive just one request for that file so the test exercises the memory cache. Run `--tls` separately to test rejection of an untrusted certificate by the staged application.

For the HTTP-only version of the native navigation test, serve `tests/fixtures/navigation` from the SaoLa root in one terminal.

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

Run the portable stage tooling tests with Python 3.11 or later.

```powershell
python -B -m unittest discover -s tests -p test_stage_tools.py
```

## Qualify recovery after guest power loss

Use a disposable Windows x64 guest with a virtual disk separate from host data. Record the stage manifest digest, the desktop test executable's digest, the guest filesystem and virtual storage configuration, and the last observed checkpoint. Keep the results local.

Use the same checkout as the strict Windows stage. Run the following on the build machine, setting `$testBinary` to the executable reported by the first command. The recovery hooks compile only in the Windows test binary.

```powershell
.\scripts\desktop.ps1 test -Arguments @('--no-run')
python -B scripts/stage_recovery.py $stagedDirectory --manifest-sha256 $expectedHash --test-binary $testBinary
```

The tool checks the stage and copies its DLLs and notices into a new private kit under `.saola` with the test executable and guest runner. Transfer the kit to the guest. Keep the printed recovery manifest and runner digests separately. Use an empty working directory on a guest-only disk, outside the kit. Set `$kit` to the full kit directory, `$kitHash` to the recovery manifest digest and `$runnerHash` to the runner digest. Run these setup lines before each guest session, including after restarting. Use the same case and working directory for all three steps.

```powershell
$runner = Join-Path $kit 'recovery-guest.ps1'
if ((Get-FileHash -LiteralPath $runner -Algorithm SHA256).Hash -ne $runnerHash) { throw 'Runner hash mismatch' }
$options = @{ Kit = $kit; ManifestSha256 = $kitHash; Case = 'staged' }
```

Prepare a fresh profile. Confirm one test passed, then save the clean guest baseline with that directory on disk before running the hold step.

```powershell
& $runner @options -Step prepare
# Save the prepared guest baseline here.
& $runner @options -Step hold
```

Wait for the console to report the selected checkpoint. Record the 12-character code outside the guest. The test thread parks with the profile lock held. Interrupt power to the disposable guest through its hypervisor and retain the external power event record. The runner performs no power operations. After restarting the guest, restore the setup variables and set `$observedCode` to the code from the console.

```powershell
& $runner @options -Step verify -Checkpoint $observedCode
```

| Interruption point | Expected result after restarting the guest |
| --- | --- |
| `staged` after syncing a candidate but before replacing `library.json` | The committed bookmark and prior visit remain readable. Reopening discards any abandoned candidate. |
| `replaced` immediately after replacing `library.json` | The reopened profile contains both visits and the original bookmark. |
| `settings-staged` after syncing the replacement settings | The previous language and privacy choices survive. Reopening discards the abandoned candidate. |
| `settings-replaced` immediately after replacing `settings.json` | The new language persists with history recording and remote suggestions both off. The visit, bookmark, site data and cache remain intact. |
| `deleting` after removing the library and settings but before deleting site data | The deletion marker prevents reopening. Retrying deletion removes managed data and preserves the unrelated file. A subsequent open starts with an empty Library. |
| `deleted` immediately after removing the deletion marker | Before the first reopen, the library, settings, abandoned writes, site storage, cache and deletion marker must all be absent. The unrelated file survives and the Library opens empty. |

Use a fresh baseline for each case. The runner verifies the kit binaries and refuses mismatched cases, checkpoint codes and same-boot checks. Its local record includes the guest boot time. Keep it out of version control. A changed boot time alone cannot prove power loss. Only count a run when the external record confirms the intended interruption at the observed checkpoint and the profile checks pass. The native tests and abrupt-termination smoke check cover process exit. Guest power-loss qualification is still pending.
