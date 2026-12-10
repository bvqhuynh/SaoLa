# Architecture

Target (not implemented): native egui/winit shell → browser controller → Servo embedder → Servo web platform. The controller owns tab metadata and dispatches UI events; engine callbacks update state. Servo owns actual navigation, rendering, networking, JS and web security. Do not build a parallel HTTP client to impersonate browser navigation.

Current workspace: `saola` CLI smoke scaffold and `saola-core` engine-neutral tab identity. Add an engine integration crate only after validating upstream embedding. Initially keep integration on the upstream-supported event loop; avoid premature async/runtime assumptions. For each tab distinguish requested URL, committed URL, title and loading state. Use engine events rather than treating a requested URL as trusted committed origin.

Decision record: independent SaoLa workspace plus separate pinned Servo checkout for the integration spike; final dependency method (published crate, git revision, or upstream shell adaptation) is pending investigation. Do not copy upstream code without preserving notices. SQLite, privacy and AI are optional later milestones.
