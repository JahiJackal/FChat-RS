# Feather

A lightweight, native Rust F-Chat desktop client inspired by [Horizon](https://github.com/Fchat-Horizon/Horizon), built with `egui`/`eframe` and `tokio` — zero Electron overhead.

## Features

- **Native Rust performance**: Low RAM footprint, instant startup, zero Electron overhead.
- **Full F-Chat 2.0 protocol**: Multi-character tabs (up to 3), official & private channels, DMs, typing indicators, auto-reconnect, slash commands, RP Ad Center & Auto-Ad Launcher.
- **Horizon compatibility**:
  - Byte-for-byte compatible binary chat logs (`<key>` + `<key>.idx`) and Horizon `.zip` backup importer.
  - **Horizon / Rising custom portraits** (`[url=...]Horizon Portrait[/url]`, supporting images, GIFs, and looping videos).
  - Automatic EIcon index download, disk cache, and hourly delta refresh.
  - BBCode editor with Horizon keyboard shortcuts (including `Ctrl+D` color autocomplete) and auto-URL paste wrapping.
- **Rich media & profiles**:
  - Inline DM image/video embeds & hover previews for chat links (PNG/JPG/GIF/WebP, MP4/WebM via `ffmpeg`, Twitter/X, Redgifs, Imgur, YouTube, e621).
  - Two-tier (LRU RAM + persistent disk) profile picture cache with stale-while-revalidate.
  - Full profile viewer with 4-column expandable kink cards, 3-mode gallery with full-res hover & lightbox, friend requests, and F-List memos.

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

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and PR guidelines, [ARCHITECTURE.md](ARCHITECTURE.md) for the crate & state architecture, and [AGENTS.md](AGENTS.md) for project conventions.

## License

Feather is licensed under the [GNU General Public License v3.0](LICENSE).
