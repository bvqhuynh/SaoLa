# SaoLa — instructions for Codex

## Mission
Build SaoLa, a native Rust desktop browser powered by Servo. Windows x64 is the first target; portability is desirable. Start with a working single-window browser, not a full browser suite. English identifiers and project docs; communicate with the owner in Vietnamese when appropriate.

## Read first
Read README.md, docs/ARCHITECTURE.md, docs/ROADMAP.md, docs/SECURITY.md and docs/STATUS.md. Work on the first unfinished milestone unless the owner requests otherwise.

## Engineering rules
- Use Servo, not Chromium, CEF, Wry or a mock engine as a substitute. The CLI scaffold is not a browser.
- Inspect the checked-out Servo revision and its servoshell/embedding examples before writing integration code. Never invent Servo API names. Pin the tested revision and document its native dependencies and toolchain.
- Prefer native Rust UI with egui/winit if compatible with that revision. Follow upstream event-loop, rendering and thread ownership requirements. Keep platform-specific code isolated.
- Keep the core independent of Servo where practical. Add crates only when useful. Prefer typed errors, small functions, idiomatic Rust, and minimal dependencies. Avoid unsafe in first-party code; document any unavoidable exception and seek review.
- Preserve upstream licenses and notices. Do not choose a project distribution license on behalf of the owner.
- Do not add AI, telemetry, proxy interception, extensions or account sync before core navigation is working and the owner approves scope.
- Never disable TLS validation, origin checks, sandboxing or other security controls to make a demo work. Do not claim isolation or compatibility without evidence.
- Do not download or execute arbitrary scripts from web pages. Ask before privileged installs, destructive actions or publishing. Do not commit credentials or customer data.

## Validation
Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` and `cargo build --workspace --locked` for the scaffold. Add separate native Servo checks as integration lands. If a check cannot run, state why and report the actual outcome. Use a local deterministic HTTP fixture for browser smoke tests. Record the target platform and architecture, pinned revision, reproducible commands, and outcomes. Keep personal identifiers, absolute local paths, host OS builds, installed-tool inventories, and raw logs out of committed documentation.

## Workflow
Inspect git status; preserve owner edits. Make small reviewable changes. Update docs/STATUS.md with completed work, validation, blockers and next action after each milestone. Update roadmap only with evidence. Do not commit or push unless asked. End with changed files, tests and known limitations.
