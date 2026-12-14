# Changelog

## Unreleased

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
