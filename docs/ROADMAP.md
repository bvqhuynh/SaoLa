# Roadmap

- [x] M0: Verify native Windows tools; fetch and pin Servo; build and launch upstream servoshell; record commands and revision.
- [x] M1: Choose supported embedding path based on that revision. Implement SaoLa-owned native window rendering about:blank and a local HTML fixture through Servo. Document engine wiring and native build steps. No fake rendering.
- [x] M2: Address bar, committed URL, back/forward/reload, loading and error states, resize/input handling. Smoke test local fixture and one HTTPS site; fail closed on invalid certificates.
- [x] M3: Multi-tab lifecycle, history/bookmarks, explicit profile/data handling. Test tab closure and resource cleanup; do not claim tab isolation.
- [x] M4: Review permissions, downloads, sandbox/process isolation, dependency updates and crash behavior. Define release criteria before distributing. [Security review](SECURITY.md)
- [x] Desktop alpha GUI: Provide tabs, address entry, navigation controls, a new-tab page, and a Library panel for bookmarks and history. Validate the native window and stage a local Windows x64 build.
- [ ] M5: privacy controls, security inspector, scoped proxy support, and local AI with explicit data and action controls.
  - [x] Add a visit recording toggle and make remote search suggestions opt-in when the profile has no saved choice.
  - [x] Remove an individual address from History and matching closed tabs while preserving bookmarks.
  - [x] Show the committed page origin, address protocol, and permission policy in the toolbar.
  - [x] Delete saved data for managed profiles and verify locking, interruption recovery, and filesystem boundaries on Windows x64.
  - [ ] Qualify profile write and deletion recovery after power loss on a disposable Windows system.
  - [x] Show the active document's certificate fingerprint and reported mixed-content blocks through the pinned [Servo patch](../patches/servo/document-security.patch).
  - [ ] Review the [proposed proxy and local AI boundaries](SECURITY.md#proposed-m5-boundaries) with the owner before implementation.

Each milestone requires reproducible commands and recorded checks. No calendar deadline is assumed.
