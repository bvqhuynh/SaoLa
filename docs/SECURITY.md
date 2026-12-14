# Security baseline

SaoLa is a development build for local fixtures and test data. Treat web content, URLs, scripts, files, and engine callbacks as untrusted. Servo handles web origins and TLS validation. Keep the native chrome separate from page content and keep secrets out of logs and the repository.

## Windows x64 review

| Area | Current behavior |
| --- | --- |
| Navigation and TLS | The address bar accepts HTTP(S) URLs without embedded credentials and `about:blank`. The navigation delegate rejects other schemes, with `data`, `blob`, and `about:srcdoc` available to Servo page content. The application leaves certificate verification enabled and has no certificate override or trust-store changes. |
| Search suggestions | When suggestions are enabled, the address bar sends eligible search text to the selected engine over HTTPS after a short typing pause. Turning suggestions off cancels pending requests. Suggestion requests use fixed endpoints and platform certificate validation. Responses have a size limit and the interface renders suggestions as plain text. Selecting a suggestion searches for the text through the selected engine. |
| Permissions | The embedder denies permission requests and dismisses file selection. Upstream defaults deny protocol registrations and supply no HTTP authentication credentials. Page requests for new windows are ignored. |
| Downloads | The patched engine stops navigations with `Content-Disposition: attachment` before creating a document. A stopped top-level navigation keeps the current page and reports the stop to the shell. The shell discards the attachment response. |
| Process isolation | Tabs have individual WebViews and share an engine process and profile. The pinned engine excludes Windows from its content sandbox implementation. The reviewed upstream `main` revision also excludes Windows. [Servo sandbox source](https://github.com/servo/servo/blob/6099a3518be36fa4d8ce3f2ad641831e0a8da25c/components/servo/servo.rs) |
| Profile data | The default library is in memory and Servo uses temporary directories. An explicit saved profile stores history, bookmarks, and engine storage and cache. Library updates replace the file atomically under a single-writer lock. Reopening discards abandoned staging files. **Clear history…** removes the Library's saved visits and preserves bookmarks. Files in a temporary profile can survive abnormal termination. Treat saved profiles as sensitive. |
| Crashes | The UI handles a reported WebView crash as a page failure. A whole-process failure can close the entire browser. Tabs are opened fresh on startup. |

## Windows sandbox handoff

- **Process launch.** On Windows, the pinned Servo constellation starts its own executable with `--content-process` using a regular process launch and records an unsandboxed child. The content startup's `create_sandbox` path rejects Windows. SaoLa currently opens embedded Servo in one process. Its CLI also needs a content-child entry point like servoshell's before multiprocess mode can work. [Servo launcher](https://github.com/servo/servo/blob/f8da2e904111d7aafae4f15317f9ee543d0243ba/components/constellation/sandboxing.rs#L150) · [Servo content startup](https://github.com/servo/servo/blob/f8da2e904111d7aafae4f15317f9ee543d0243ba/components/servo/servo.rs#L1461) · [Servoshell CLI](https://github.com/servo/servo/blob/f8da2e904111d7aafae4f15317f9ee543d0243ba/ports/servoshell/desktop/cli.rs#L20)
- **IPC across the sandbox boundary.** The Windows `ipc-channel` backend opens named pipes and uses `PROCESS_DUP_HANDLE` to transfer handles. With a restricted child, validate who can connect and which handles can cross. Keep any access to the privileged browser process on the broker side. Prototype one authenticated IPC round trip with the restricted child before enabling page loads. [Windows IPC documentation](https://learn.microsoft.com/en-us/windows/apps/develop/communication/interprocess-communication)
- **Validation on Windows x64.** AppContainer is a candidate for launching the child with an OS-enforced token and explicit capabilities. Verify the child token, denied direct access to an unrelated test file and direct network connections, and permitted browser-mediated requests. Exercise fonts, media, rendering, and child shutdown under the same policy. [Launching an AppContainer](https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer)

## Dependency review

The RustSec scan found no advisories in the CLI lockfile. Updating `p521` and `ecdsa` in the desktop lockfile cleared its P-521 advisory. The desktop scan still reports two advisories, plus warnings for yanked and unmaintained packages. [RustSec Advisory Database](https://rustsec.org/)

- Servo still selects `libsqlite3-sys` 0.36.0, so the lockfile scan still reports the SQLite advisory. The SaoLa Windows build uses that crate's supported static linking configuration to compile the official SQLite 3.54.1 source. The wrapper checks the archive and amalgamation hashes. Native tests check the linked runtime version, and PE import inspection confirmed the executable imports no SQLite DLL. Keep confirming the native input until Servo can take the dependency update. [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) · [SQLite 3.54.1](https://www.sqlite.org/releaselog/3_54_1.html)
- The older `cookie` dependency comes through upstream WebDriver. Its advisory applies to platforms with `fork`, outside the Windows x64 target. Recheck it when qualifying another platform. [RUSTSEC-2026-0594](https://rustsec.org/advisories/RUSTSEC-2026-0594.html)

With [`cargo-audit`](https://github.com/rustsec/rustsec/tree/main/cargo-audit) installed, run these commands from the SaoLa root. Review the desktop report against the Windows dependency tree because the lockfile also covers other platforms.

```powershell
cargo audit --file Cargo.lock
cargo audit --file desktop/Cargo.lock
Set-Location vendor/servo
cargo tree --manifest-path ../../desktop/Cargo.toml --locked --target x86_64-pc-windows-msvc
llvm-readobj.exe --coff-imports target/debug/saola-desktop.exe
```

## Release criteria

- Verify a sandboxed content process on Windows x64 before recommending general browsing. This requires Windows content-process sandbox support in Servo and tests of the resulting OS restrictions.
- Keep the attachment-navigation regression in the release checks. Qualify downloads with controlled fixtures if a download handler is added. Continue the permission, invalid TLS, origin, external-scheme, and file-picker checks when changing embedder or engine behavior.
- Keep both profile recovery checks. The native test stops a child after syncing the candidate library and before replacement. The smoke test covers abrupt exit after a completed write. Qualify full-profile deletion and power-loss recovery before distributing binaries.
- Audit both Cargo lockfiles and the pinned Servo revision. Include separately bundled native components and media libraries in the release inventory. Review advisories against the target graph and the actual linked libraries. For an engine update, review the revision pin, desktop lockfile, and the [build and smoke checks](BUILD.md) together.
- Preserve upstream license notices in any package. The local staging action includes Servo notices and a manifest with the revision, patch hash, and file hashes. Finalize licensing and a security contact with the owner, review all packaged components, and verify artifact signing before public distribution.

Any future proxy inspection requires explicit consent and authorized scope. Any future AI feature requires opt-in data access and separate approval for side effects.
