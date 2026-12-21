# Contributing to Feather

Thank you for your interest in contributing to **Feather**!

## Prerequisites

- **Rust** (stable toolchain via [rustup](https://rustup.rs/)).
- **Linux build dependencies** (Debian/Ubuntu):
  ```bash
  sudo apt-get install -y \
    libasound2-dev \
    libdbus-1-dev \
    libssl-dev \
    libwayland-dev \
    libxkbcommon-dev \
    pkg-config
  ```
- **Optional — Windows cross-compilation & Wine testing on Linux**:
  ```bash
  sudo apt-get install -y mingw-w64 wine
  rustup target add x86_64-pc-windows-gnu
  ./run-wine.sh
  ```

## Development Workflow

```bash
# Run all workspace tests
cargo test --workspace

# Check for zero warnings (matches CI)
RUSTFLAGS="-D warnings" cargo test --workspace

# Build optimized release binary
cargo build --release

# Install locally on Linux (~/.local/bin/feather + desktop entry & icons)
./install.sh

# Cross-check Windows target from Linux
cargo check --target x86_64-pc-windows-gnu
```

## Coding Conventions

- Read [AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md) before making changes.
- **Modularity**: Keep new or edited modules under ~500 lines and place feature code in domain subfolders under `crates/horizon-ui/src/` (e.g. `chat/`, `visualiser/`, `bbcode/`, `cache/`).
- **Zero warnings**: Both Linux and Windows builds must compile cleanly with zero warnings.
- **Tests**: Add unit tests for new parsing, state, caching, or UI-logic behavior.
- **Horizon compatibility**: Do not break two-way compatibility with Horizon binary logs or v2 `.zip` backups.
- **Formatting**: Format Rust code with `cargo fmt` (see [rustfmt.toml](rustfmt.toml)).

## Pull Requests

1. Keep PRs focused on a single feature or bug fix.
2. Verify `cargo test --workspace` and `cargo build --release` pass with zero warnings.
3. Add a brief summary of user-facing changes (and note if you tested on Linux, Windows, or Wine).
