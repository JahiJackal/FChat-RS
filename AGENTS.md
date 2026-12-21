---
description: Code organization, file size limits, and Feather project conventions for AI agents and contributors.
---

# Feather Agent & Contributor Rules

Read [ARCHITECTURE.md](ARCHITECTURE.md) before making non-trivial changes — it documents the 5-crate layout, cross-tab shared state vs. per-character state, UI event flow, and key platform/egui invariants.

## Code Organization & Modularity
- **500-Line File Cap**: Treat ~500 lines as the upper threshold for any source file. If a file approaches or passes 500 lines, split it into smaller, focused modules.
- **Feature Subfolders**: Group related modules into subfolders by domain/feature (e.g. `visualiser/`, `profile/`, `settings/`, `chat/`, `media/`, `cache/`, `bbcode/`, `backup/`) instead of adding flat files directly under `src/`.
- **Incremental Extraction**: Do not rewrite unrelated legacy files unprompted, but whenever adding features or fixing bugs in an oversized file (`app.rs`, `modals.rs`, `session.rs`), extract the code being worked on into modular files inside the appropriate feature subfolder.

## Build, Verification & Compatibility
- **Zero Warnings**: Keep `cargo test --workspace` and `cargo build --release` 100% warning-free on both Linux and Windows (`RUSTFLAGS="-D warnings"` is enforced in CI).
- **Platform Guards**: Gate OS-specific imports and code cleanly with `#[cfg(target_os = "linux")]` / `#[cfg(target_os = "windows")]` so Windows cross-compilation (`cargo check --target x86_64-pc-windows-gnu`) stays warning-free.
- **Unit Tests**: Add focused unit tests for new logic, parsers, eviction rules, or bug regressions.
- **Horizon Compatibility**: Binary chat logs (`<key>` + `<key>.idx`) and `.zip` backup import/export must remain 100% two-way compatible with Horizon.
- **Local Linux Install**: After UI or feature changes, rebuild release and reinstall locally via `./install.sh` (or test the Windows build in Wine via `./run-wine.sh`).
