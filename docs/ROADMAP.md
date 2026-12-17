# Roadmap

- [x] M0: Verify native Windows tools; fetch and pin Servo; build and launch upstream servoshell; record commands and revision.
- [x] M1: Choose supported embedding path based on that revision. Implement SaoLa-owned native window rendering about:blank and a local HTML fixture through Servo. Document engine wiring and native build steps. No fake rendering.
- [x] M2: Address bar, committed URL, back/forward/reload, loading and error states, resize/input handling. Smoke test local fixture and one HTTPS site; fail closed on invalid certificates.
- [x] M3: Multi-tab lifecycle, history/bookmarks, explicit profile/data handling. Test tab closure and resource cleanup; do not claim tab isolation.
- [x] M4: Review permissions, downloads, sandbox/process isolation, dependency updates and crash behavior. Define release criteria before distributing. [Security review](SECURITY.md)
- [x] Desktop alpha GUI: Provide tabs, address entry, navigation controls, a new-tab page, and a Library panel for bookmarks and history. Validate the native window and stage a local Windows x64 build.
- [ ] M5: privacy controls, security inspector, scoped proxy support, and local AI with explicit data and action controls.
  - [x] Provide separate controls for visit recording and remote search suggestions. Enable suggestions by default and preserve an explicit opt-out.
  - [x] Remove an individual address from History and matching closed tabs while preserving bookmarks.
  - [x] Show the committed page origin, address protocol, and permission policy in the toolbar.
  - [x] Delete saved data for managed profiles and verify locking, interruption recovery, and filesystem boundaries on Windows x64.
  - [ ] Qualify profile write and deletion recovery after power loss on a disposable Windows system.
  - [ ] Restore document fingerprint and mixed-content diagnostics when a public Servo API provides them.
  - [ ] Review the [proposed proxy and local AI boundaries](SECURITY.md#proposed-m5-boundaries) with the owner before implementation.

## Official Servo releases

- [x] Pin [v0.9.0](https://github.com/servo/servo/releases/tag/v0.9.0), reject modified checkouts and use the public API through `saola-engine`.
- [x] Compare the current tag to the latest release and run the [compatibility checks](BUILD.md#updating-servo).
- [ ] Qualify attachment handling with an upstream fix or public navigation response API. Keep release staging blocked until the attachment fixtures pass.

## Website rendering

- [x] Preserve CSS paint on grouped SVG paths through the [adapter](ARCHITECTURE.md#inline-svg-paint). Verify switching from a line to colored candles in the [content fixture](BUILD.md#website-rendering-and-playback).
- [x] Enable Servo's `IntersectionObserver` and check visibility-triggered image loading in the native test.
- [x] Reuse unchanged page frames during browser interface redraws and check that pending page updates coalesce.
- [x] Align pointer input and page rendering at fractional display scales. Check Vietnamese text wrapping and a responsive PNG at two page zoom levels.
- [x] Exercise moving 720p VP9 and H.264 clips, wheel input, scrolling and animation in the [Windows native test](BUILD.md#website-rendering-and-playback).
- [x] Verify painted SVG, HTML, Canvas and PNG updates after DOM and stylesheet changes, including CSS variables and inherited colors.
- [ ] Track the redundant GStreamer selection warning upstream.
- [x] Verify pause, seek, tab switching and completion on an eight-second H.264 clip with muted AAC.
- [ ] Check frame retention after playback ends, measure sustained playback and audio synchronization, then verify changes between distinct audio tracks.

Each milestone requires reproducible commands and recorded checks. No calendar deadline is assumed.
