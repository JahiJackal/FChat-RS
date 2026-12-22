# Feather

My own F-Chat desktop client, made by using [Horizon](https://github.com/Fchat-Horizon/Horizon) code as a basis to build Rust code. Feather uses native code to reduce RAM usage.

## Download

Grab the latest prebuilt binary from the [GitHub Releases](https://github.com/JahiJackal/Feather/releases/latest) page:
- **Linux**: `Feather-<version>-x86_64.AppImage`
- **Windows**: `Feather-<version>-windows-x86_64.zip`
- **macOS (Apple Silicon & Intel)**: `Feather-<version>-macos-universal.zip`

> **macOS note**: Feather is ad-hoc signed (not notarized with a paid Apple Developer ID). On first launch after moving `Feather.app` to `/Applications`, if macOS Gatekeeper blocks it, run `xattr -cr /Applications/Feather.app` in Terminal or allow it in **System Settings → Privacy & Security**.

## Features

- **Native Rust performance**: Much lower RAM usage — a single character in Horizon and F-Chat 3.0 already uses more RAM than 3 characters in Feather.
- **Horizon compatibility**: Backups from Horizon are compatible with Feather in both directions, so you can take your logs back and forth and keep most of your settings intact. Ads, pinned eicons, and pinned channels all come across cleanly.
- **Conversation Embeds**: In conversations with friends and bookmarks, media gets embedded directly into chat, like a modern chat app.
- **Quality of Life**: Small features like **Vanish** and **Mark** allow you to hide users across all your characters, or add bold reminders and emojis to people's names.

## Building from Source

```bash
cargo build --release
```

### Linux Desktop Install

```bash
./install.sh
```

Installs `feather` to `~/.local/bin/feather`, icons to `~/.local/share/icons/hicolor/`, and a desktop launcher entry to `~/.local/share/applications/feather.desktop`.

## Releases

Pushing a tag such as `v0.1.0` automatically triggers the GitHub Actions Release workflow to build and publish:
- **Linux**: `Feather-<version>-x86_64.AppImage`
- **Windows**: `Feather-<version>-windows-x86_64.zip`
- **macOS**: `Feather-<version>-macos-universal.zip`

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and PR guidelines, [ARCHITECTURE.md](ARCHITECTURE.md) for the crate & state architecture, and [AGENTS.md](AGENTS.md) for project conventions.

## License

Feather is licensed under the [GNU General Public License v3.0](LICENSE).
