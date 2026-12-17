# SaoLa

A native desktop browser project written in Rust and powered by Servo. Windows x64 is the first target.

The Windows x64 desktop beta opens a native window with a new-tab page, navigation controls, and a Library for history and bookmarks. It renders pages through the unmodified [Servo v0.9.0 release](https://github.com/servo/servo/releases/tag/v0.9.0) and the [SaoLa engine adapter](desktop/engine/src/lib.rs) and starts with a temporary profile by default. The Rust workspace also provides a CLI scaffold. [Project status](docs/STATUS.md)

Use controlled fixtures only. [Known limitations](docs/SECURITY.md) include attachment handling and Windows process isolation.

## Get started

Install [Git](https://git-scm.com/) and [rustup](https://rustup.rs/), then open a terminal in your SaoLa checkout. Rustup reads the workspace toolchain from `rust-toolchain.toml`.

```powershell
cargo test --workspace --locked
cargo run -p saola --locked
```

The [build guide](docs/BUILD.md) covers Windows prerequisites, the Servo checkout, native build and loopback smoke test.

## Continue in Codex
Open the checkout in Codex and use [the current handoff](docs/FIRST_TASK.md). The project instructions are in [AGENTS.md](AGENTS.md).

## References

- [Servo source](https://github.com/servo/servo)
- [Servo embedding guide](https://book.servo.org/embedding/overview.html)
- [Servo build guide](https://book.servo.org/building/building.html)

The SaoLa project license is undecided. This scaffold grants no redistribution permission. Upstream dependencies retain their own licenses.
