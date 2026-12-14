# Changelog

All notable changes to **F-Chat RS** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added
- **Image Uploader (Drag-and-Drop, `Ctrl+V` Paste & Toolbar Button)**:
  - Drag and drop images onto any DM or channel (with a drop overlay) or paste clipboard images directly into the chat input (`wl-paste` on Wayland + `arboard` on X11/Windows/macOS).
  - Live chunked upload progress bar above the chat input with automatic BBCode `[url=...][/url]` link insertion.
  - Built-in **Catbox** (`catbox.moe`) and **ImgChest** (`api.imgchest.com`) providers, plus **ShareX Custom Uploader (`.sxcu`)** support (file import, JSON paste, `$json:...$` / `{json:...}` / `$response$` URL extraction).
  - Optional smart image optimization before upload (Lanczos3 resize, opaque PNG/BMP → JPEG conversion, preserving alpha PNGs and animated GIFs).
  - New **Settings → Image Uploader** tab with provider selection, credential fields, `.sxcu` management, and a live **Test** button.
- **Top-Left Character Hover Preview Card**:
  - Hovering over any character's name or avatar (chat messages, Console events, `[user]` / `[icon]` tags, DM header, PM list, and friends/members list) displays a sleek foreground card in the top-left of the window showing their 76×76 profile pic (including Horizon Portraits), bold gender-colored name, status, gender, Friend/Bookmark/Chat Op badges, memo, and full BBCode status text.
- **True Bold Font Rendering**:
  - Bundled `NotoSans-Bold.ttf` with a dedicated `bold` font family (and automatic bold-sibling lookup for custom UI fonts) so bold character names and `[b]` BBCode render with real bold weight.

### Changed
- **Console Character Names**: Removed underlining from `[user]` character names on the Console tab and rendered them in bold instead.

### Fixed
- **Notification Sound Playback**: Converted `attention.wav` from a misnamed MP3 into a standard 16-bit 44.1 kHz PCM WAV so the **Test** button and chat/DM notification sounds play reliably, added audio error warning logs, and added a unit test verifying all 8 bundled sounds decode cleanly.
- **Linux Wayland Drag-and-Drop**: Enabled explicit viewport drag-and-drop and preferred XWayland (`with_x11()`) on Linux when `DISPLAY` is available so file drag-and-drop works seamlessly on Wayland desktops (can be overridden with `FCHAT_FORCE_WAYLAND=1`).

---

## [0.1.0] - 2026-12-14

### Added
- Initial release of **F-Chat RS** — a native Rust desktop F-Chat client built with `egui`/`eframe`, `tokio`, and `reqwest`.
- Full F-Chat WebSocket protocol & F-List API integration, multi-character tabs, automatic EIcon index sync, and Horizon-compatible binary log storage & `.zip` backup import.
- Modern & Classic chat layouts with fused message cards, full BBCode parser/renderer, Horizon / Rising custom portraits (images, GIFs, and videos), inline DM media embeds, and hover media previews.
- Full-screen unmovable Profile modal with 4-column expandable Kink cards, 3-mode gallery with lightbox, memo editor, and Add/Remove Friend support.
- Bundled Roboto Regular + Noto Emoji + broad Unicode script fallbacks, 5 color themes, Lucide-style vector icons, and Linux desktop installer (`install.sh`).
- GitHub Actions CI (`ci.yml`) and automated release builds (`release.yml`) for **Linux x86_64 AppImage** and **Windows x86_64 ZIP**.
