# Changelog

## Unreleased

### Search

- Enable search suggestions by default for profiles without a saved choice. Turn off **Show search suggestions** in Settings to stop sending queries while typing. Existing opt-outs are preserved.

### Engine

- Use the official Servo v0.9.0 release through the new `saola-engine` adapter. Check the tag and commit before building and show the release in About.
- Retire the four local engine patches. The site popup now explains when document certificate and mixed-content details are unavailable. Attachment handling remains a release blocker.
- Add a release checker and native tests for DOM, SVG, Canvas and PNG updates, video seeking, switching tabs and resuming playback.

### Website rendering

- Restore chart lines, transparent overlays, fading gradients and colored candlesticks on unmodified Servo v0.9.0. Refresh inline SVG paint after DOM and stylesheet changes through the SaoLa adapter.

- Enable Servo's `IntersectionObserver` so sites that depend on it can finish starting up and load visible images.
- Reuse the last Servo frame when only the browser interface changes. Servo's refresh driver now schedules page animation without a second 16 ms browser timer.
- Use the same physical pixel bounds for the displayed page and pointer input at fractional display scales.
- Report mouse wheel distances in pixels after converting line ticks. Preserve trackpad pixel deltas.
- Exercise Vietnamese text wrapping, PNG scaling, scrolling, animation and moving VP9 and H.264 video in the Windows native test.

## 0.1.0-beta.0

### Fixed

- When a settings write fails, the toolbar keeps an **Unsaved changes** shortcut visible after Settings closes. **Retry saving** writes the current choices without requiring a change to history or suggestion preferences.
- An unreadable settings file now pauses history recording and online suggestions. Opening a page preserves the existing Library and the damaged preferences file. Settings explains when the file will be replaced.

### Added

- Added **Reopen closed tab** to the toolbar menu and `Ctrl+Shift+T` to reopen the latest closed web page in the current session. The tab returns to its previous position when available and uses its previous zoom level.
- Added a tab context menu to duplicate a web tab, copy its address, or close it. Duplicating opens the committed address beside the original tab and keeps its zoom level.
- Added **Save browsing history** in Settings. Turning it off pauses new visits and discards the list of closed tabs available to reopen. Saved visits remain available to clear from the Library.
- Added **Remove from history** beside each visit. It also removes matching closed tabs and preserves bookmarks.
- Added **Site information** to the HTTP or HTTPS button beside the address bar. It shows the committed page origin, the address protocol, and SaoLa's permission policy.
- HTTPS site information now shows the SHA-256 fingerprint of the page certificate when available. It warns when Servo reports blocking mixed content for the current page.
- Opening a cached HTTPS frame as a page preserves its own certificate fingerprint and resets the previous page's content warning.
- Added `--delete-profile DIRECTORY` for saved profiles initialized in an empty directory by this build. It removes the profile's library, preferences, site storage, and cache while preserving unrelated files in the directory.

### Changed

- Updated the application version to `0.1.0-beta.0`.
- Made remote search suggestions opt-in for profiles with no saved choice. Local address suggestions and submitted searches remain available.
- Clearing history also removes the list of tabs available to reopen.
- Saved profiles now reject redirected roots and managed entries during startup. Windows protects the active profile lock against replacement.
- Windows x64 staging now uses the GStreamer SDK selected by Servo, verifies the architecture of each executable and DLL, includes the SDK's license notices, and checks decoding with loopback WAV, AAC, Vorbis, H.264, and VP9 fixtures.
- Added `stage -GStreamerRuntime DIRECTORY` to check an alternate GStreamer SDK against the same executable and Servo's existing plugin list, including the symbols imported from the selected SDK DLLs.
- Added embedded media DLL version information to the staging manifest for dependency review.
- Added a loopback DTLS probe for staged GStreamer DLLs.
- Added `stage -StrictMediaShutdown` to fail media validation if GLib reports a critical during decoding or shutdown.
- Added a standalone Windows stage verifier that checks hashes and executable architecture after transferring a development build.
- Added `--check-project` to compare a staged build with the checkout's application version, Servo revision and both patch hashes.
- Added a build-time comparison of media DLLs and notices against their original files. Alternate runtime staging detects a missing `vcruntime140_1.dll` even when Windows can load a system copy.
- Added `stage -ReferenceStage` to catch reassigned DLL ordinals when upgrading an existing media runtime.
- Updated the Windows build's statically linked SQLite to 3.55.0 and verify the source archive against SQLite's published SHA3-256.

## 0.1.0-alpha.0

### Added

- Added a native new-tab page with shortcuts to the address bar, Bookmarks, and History.
- Added a toolbar menu for **New tab**, **History**, **Bookmarks**, **Settings**, **About SaoLa**, and **Page zoom**. **About SaoLa** shows the application version and Servo revision.
- Added saved preferences for light, dark, and system appearance, English and Vietnamese interface text, and the default search engine. Changes take effect immediately.
- Added address-bar search with DuckDuckGo as the default and Google and Bing as alternatives. Search engine suggestions can be turned off in Settings.
- Added address-bar matches for bookmark and history titles and URLs. Bookmarks appear first, duplicate URLs share one entry, and local matches are available with search engine suggestions off. Use Up and Down to select, Enter to open, or Escape to dismiss the list.
- Added per-tab page zoom from 50% to 300%. Use the toolbar menu or `Ctrl++`, `Ctrl+-`, and `Ctrl+0`.
- Added `Ctrl+Tab` and `Ctrl+Shift+Tab` to cycle through tabs, and `Ctrl+1` through `Ctrl+9` to select a tab by position. Added `Ctrl+H` for History, `Ctrl+D` to toggle the current bookmark, and `Alt+Left` and `Alt+Right` for navigation.

### Changed

- Redesigned the navigation and tab bars. Each tab contains its close button, **+** follows the final tab, and tabs narrow before the strip starts scrolling.
- Replaced the Library dropdown with a side panel containing separate, filterable Bookmarks and History views. Clearing history uses a confirmation dialog and preserves bookmarks.
- Focused the address bar automatically when opening a blank tab and added a connection indicator for pages served over HTTP.

### Fixed

- Kept the page viewport steady as the loading indicator appears and disappears.
- Kept browser shortcuts and dialog input in the browser interface when web content has focus.
- Discarded stale search suggestions after the query changes or the list is dismissed. Incoming results preserve the highlighted local match.

### Build and verification

- Added `saola-desktop.exe --version` and recorded the verified version in the Windows x64 staging manifest. Staged builds include the license for the bundled Noto Sans font.
- Expanded the native test suite to 18 tests covering keyboard input, tab layout, page zoom, settings persistence, and suggestions. Windows x64 staging smoke checks passed for rendering, TLS rejection, attachment handling, and profile recovery.

## Foundation

- Added the initial Rust workspace and Codex handoff.
- Verified the pinned upstream servoshell builds and renders the local HTML fixture on Windows x64.
