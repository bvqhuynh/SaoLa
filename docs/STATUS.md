# Project handoff

M0 through M4 are complete on the Windows x64 target. The [pinned Servo revision](../servo-revision.txt) powers the SaoLa desktop window, including navigation, page rendering, and a WebView per tab. History and bookmarks stay in memory by default and can persist in an explicitly selected profile. The separate workspace CLI remains available for scaffold checks.

## Validation

| Scope | Result |
| --- | --- |
| Rust workspace | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, and `cargo build --workspace --locked` passed. |
| Upstream Servo | The debug build with GStreamer passed. The native shell opened `about:blank` and rendered the [HTTP fixture](../tests/fixtures/m0/index.html), including the background color set by JavaScript. |
| SaoLa desktop | The debug build, desktop formatting check, Clippy for the application crate, and all nine desktop tests passed. `scripts/smoke-desktop.py` confirmed both the white `about:blank` frame and the JavaScript-set green frame returned by the HTTP fixture. |
| Navigation and input | The native loopback test passed for URL commit, resize, Back, Forward, Reload, and a click routed through the page input handler. The address parser and pending-versus-committed address tests passed. |
| Tabs and profile | The native loopback test opened and switched tabs, closed active and inactive tabs, and verified release of closed WebView delegates. It populated the saved history, cleared it through the session command, and reopened the profile to confirm it was empty and the bookmark remained. The profile tests also cover temporary storage and concurrent-open rejection. |
| Permission, cryptography, and crash handling | On a loopback page, the test build exposed a simulated geolocation backend and the page received a permission-denied result. WebCrypto signed and verified a message using P-521. A synthetic WebView crash notification set the affected tab's failed state, and Reload completed through the engine. |
| Origin and file access | The loopback test read a same-origin frame and confirmed that reading a loaded cross-origin frame raised `SecurityError`. A click on a file input reached the native delegate and dismissed the picker. The page-navigation policy test rejected external schemes and credentials. |
| Profile recovery | A test child stopped after syncing a staging file and before replacing `library.json`. Reopening preserved the last committed history, removed the abandoned staging file, and kept an unrelated file. `scripts/smoke-desktop.py --profile-recovery` also verified a completed history write survives abrupt termination. |
| Attachment behavior | `scripts/smoke-desktop.py --attachments` verified that the patched engine stopped direct and redirected attachment navigations, rejected a duplicate header containing `attachment`, and kept both same-origin and cross-origin iframe attachments out of document rendering. Inline navigation and iframe controls still rendered. |
| Rendering and history optimization | The tab strip borrows tab state during rendering. A repeated visit with the same latest URL and title skips the history-file write. A regression test covers the skipped write and confirms that a failed update preserves the previous history. |
| HTTPS | A manual draw at `https://example.com/` rendered the site. `scripts/smoke-desktop.py --tls` confirmed that the loopback TLS server received a certificate rejection and no successful TLS session. |
| Dependency review | RustSec reported no advisories for the CLI lockfile. The desktop lockfile update cleared the P-521 advisory. The Windows build now links SQLite 3.54.1 statically, and the runtime check and PE import inspection passed. RustSec still reports the older Rust binding listed in the lockfile. See the [security review](SECURITY.md) for the native dependency review and reproduction steps. |
| Windows x64 stage | `scripts/desktop.ps1 stage` assembled a local development folder. HTML rendering, TLS rejection, attachment handling, and profile recovery passed with the staged binary and DLLs outside the vendor working directory. The output includes runtime files, Servo notices, and a SHA-256 manifest. |

Upstream Servo emitted warnings during the build and shutdown. The desktop capture runs exited successfully. See the [build guide](BUILD.md) for prerequisites and reproduction steps.

## Release status

The desktop build and local staging action are ready for development with controlled fixtures. Work on Windows content sandbox support is on hold. Public distribution still depends on engine isolation, release packaging and signing, licensing, and full-profile deletion and power-loss qualification. See the [release criteria](SECURITY.md#release-criteria). The broader M5 features remain optional and require scoped owner approval.
