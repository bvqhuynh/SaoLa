# Project handoff

M0 is complete. The upstream servoshell built from the [pinned Servo revision](../servo-revision.txt) opens a native window and renders a loopback HTML fixture on the Windows x64 target. The SaoLa executable remains a CLI scaffold backed by the engine-neutral `saola-core` crate.

## Validation

| Scope | Result |
| --- | --- |
| Rust workspace | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, and `cargo build --workspace --locked` passed. |
| Upstream Servo | The debug build with GStreamer passed. The native shell opened `about:blank` and rendered the [HTTP fixture](../tests/fixtures/m0/index.html), including the background color set by JavaScript. |

One manual window close emitted a GStreamer bus warning. The automated HTML fixture run exited successfully. See the [build guide](BUILD.md) for prerequisites and reproduction steps.

## Next milestone

M1 starts with one SaoLa-owned winit window, following `components/servo/examples/winit_minimal.rs` in the pinned checkout. Use `ServoBuilder`, `WindowRenderingContext`, and `WebViewBuilder` on winit's event loop. Connect Servo's waker to `Servo::spin_event_loop`, request redraw from `WebViewDelegate::notify_new_frame_ready`, and paint and present the web view on redraw. Verify `about:blank` and the same HTTP fixture in the SaoLa window.
