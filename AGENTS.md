---
description: Code organization, file size limits, and F-Chat RS project conventions.
---

# F-Chat RS Workspace Rules

## Code Organization & Modularity
- **500-Line File Cap**: Treat ~500 lines as the upper threshold for any source file. If a file approaches or passes 500 lines, split it into smaller, focused modules.
- **Feature Subfolders**: Group related modules into subfolders by domain/feature (e.g. `visualiser/`, `profile/`, `settings/`, `chat/`, `media/`, `backup/`) instead of adding flat files directly under `src/`.
- **Incremental Extraction**: Do not rewrite unrelated legacy files unprompted, but whenever adding features or fixing bugs in an oversized file, extract the code being worked on into modular files inside the appropriate feature subfolder.

## Build, Verification & Git Conventions
- **Zero Warnings**: Keep `cargo test --manifest-path horizon-rs/Cargo.toml --workspace` and `cargo build --manifest-path horizon-rs/Cargo.toml --release` warning-free with all tests passing.
- **Desktop Reinstall**: After UI or feature changes in `horizon-rs`, rebuild release and reinstall locally via `bash horizon-rs/install.sh`.
- **Git Identity**: Commit only inside `horizon-rs/` using its repo-local GitHub identity (`JahiJackal <JahiJackal@users.noreply.github.com>`). Never commit with a real name or personal email.
- **Horizon Compatibility**: Backup import/export must remain 100% two-way compatible with Horizon.
