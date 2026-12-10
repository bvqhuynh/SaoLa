# Roadmap

- [x] M0: Verify native Windows tools; fetch and pin Servo; build and launch upstream servoshell; record commands and revision.
- [ ] M1: Choose supported embedding path based on that revision. Implement SaoLa-owned native window rendering about:blank and a local HTML fixture through Servo. Document engine wiring and native build steps. No fake rendering.
- [ ] M2: Address bar, committed URL, back/forward/reload, loading and error states, resize/input handling. Smoke test local fixture and one HTTPS site; fail closed on invalid certificates.
- [ ] M3: Multi-tab lifecycle, history/bookmarks, explicit profile/data handling. Test tab closure and resource cleanup; do not claim tab isolation.
- [ ] M4: Review permissions, downloads, sandbox/process isolation, dependency updates and crash behavior. Define release criteria before distributing.
- [ ] M5 (optional, owner approval): privacy controls, security inspector, scoped proxy support, local AI with explicit data and action controls.

Each milestone requires reproducible commands and recorded checks. No calendar deadline is assumed.
