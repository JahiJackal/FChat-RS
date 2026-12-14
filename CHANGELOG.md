# Changelog

All notable changes to **F-Chat RS** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.4.0] - 2026-12-14

### Added
- **Pinned EIcons (`EIcon Picker`)**:
  - Split the EIcon Picker into two tabs: **Pinned** (opens first, with an optional filter box) and **Search**.
  - Left-click any eicon to insert `[eicon]<name>[/eicon]`; right-click any eicon in either tab to pin/unpin (or pin by exact name from the top bar). Pinned eicons persist automatically in `general_settings.json`.
- **Horizon Custom Name Colors**:
  - Parses `[color=<color>]Horizon Color[/color]` from character profile descriptions for all 12 Horizon colors (`red`, `orange`, `yellow`, `green`, `cyan`, `purple`, `blue`, `pink`, `black`, `brown`, `white`, `gray`) with dark & light theme palettes.
  - Persists discovered overrides in `name_color_overrides.json`, applies them everywhere character names are rendered, and adds a **Show Horizon custom name colors** toggle in **Settings → Appearance**.

### Fixed
- **Profile Age Infotag**: Only map numeric infotag values through `listitems` when `kind == "list"`, fixing numeric text fields like **Age** from displaying Build/Body Type strings.
- **PM Unread Highlight**: Automatically clear the active conversation's unread highlight when the window & tab are focused or when switching away to another conversation, preventing PMs from turning orange after you reply and switch tabs.

---

## [0.3.0] - 2026-12-14

### Added
- **Horizon-Style Profile Viewer**:
  - Added a dedicated left character sidebar showing a 104×104 avatar (with Horizon Portrait support & live status dot), character name & custom title, action buttons (`PM`, `Reload`, `F-List`, `Bookmark`, `Add/Remove Friend`) directly below the avatar, Quick Info (Age, Gender, Orientation, Dom/Sub Role, Position, Species, Furry Preference, Language, Created, Last Updated, Last Online, Views, Timezone), inline Memo editor, and clickable **Character List (Alts)** with avatars.
  - Reorganized the **Info** tab into multi-column category cards grouped by F-List's `infotag_groups` (*General details*, *RPing preferences*, *Sexual details*, *Contact details*, etc.).
- **Modernized Character Search**:
  - Single-column filterable category list (**Kinks** max 5, **Genders**, **Orientations**, **Languages**, **Furry Preferences**, **Roles**, **Positions**) with all options hidden until searched (plus a **Show all** toggle), removable active filter chips, and persistent **Search History**.
  - Results styled like the Friends list: **Looking for RP** characters display larger elevated cards with 56×56 profile pics and full BBCode status text, while all other statuses render as compact single-line rows, with live name/status filtering and a **Looking only** toggle.
- **Cross-Platform Symbol Font Coverage**:
  - Bundled `NotoSansSymbols-Regular.ttf` and `NotoSansSymbols2-Regular.ttf` plus Windows (`seguisym.ttf`, `segoeui.ttf`, `seguiemj.ttf`, `arial.ttf`) and macOS system fallbacks so status circles, typing indicator (`✎`), gender markers, and UI symbols render cleanly on Windows with zero missing-glyph squares.

### Changed
- **Uploaded Image BBCode Format**: Uploaded images now insert `[url=<link>]Image[/url]` instead of repeating the URL as the link text, preventing F-List from appending `[domain.com]` and breaking the tag.
- **DM Inline Embed Privacy**: Inline image/video embeds in DMs now only load automatically for friends and bookmarks; links from other users fall back to hover-to-preview.
- **Mouse Hover & Cursor Feedback**: Enabled pointing-hand cursor across all clickable widgets, widened and highlighted resizable sidebar dividers on hover/drag, and added distinct hover vs. selected states on Character Select cards.

### Fixed
- **Ad-Heavy Channel Avatar Blinking**: Switched `ImageCache` LRU eviction from per-lookup ticks to per-frame tracking, raised `MAX_RAM_TEXTURES` to 2400, and protected all textures rendered in the last 2 frames from eviction so avatars and eicons never thrash or blink.
- **X11 / XWayland Dead-Key Input**: Translated orphan `ImeEvent::Commit` events into normal `Event::Text` so `'`, `"`, `~`, `^`, and accented characters type reliably at any cursor position in `egui` `TextEdit`.
- **Hover Preview Card Blinking**: Made the top-left Character Hover Preview Card pointer-transparent (`Sense::empty()`) and added smart corner dodging (shifts to top-right when the cursor is in the top-left zone) so it never blocks or flickers over hovered elements.
- **Character Search Mapping Keys**: Fixed Roles (`subdom`) and Languages (`languagepreference`) mapping list lookups and wired Positions (`position`) into `FKS` requests.

---

## [0.2.0] - 2026-12-14

### Added
- **Image Uploader (Drag-and-Drop, `Ctrl+V` Paste & Toolbar Button)**:
  - Drag and drop images onto any DM or channel (with a drop overlay) or paste clipboard images directly into the chat input (`wl-paste` on Wayland + `arboard` on X11/Windows/macOS).
  - Live chunked upload progress bar above the chat input with automatic BBCode link insertion.
  - Built-in **Catbox** (`catbox.moe`) and **ImgChest** (`api.imgchest.com`) providers, plus **ShareX Custom Uploader (`.sxcu`)** support (file import, JSON paste, `$json:...$` / `{json:...}` / `$response$` URL extraction).
  - Optional smart image optimization before upload (Lanczos3 resize, opaque PNG/BMP → JPEG conversion, preserving alpha PNGs and animated GIFs).
  - New **Settings → Image Uploader** tab with provider selection, credential fields, `.sxcu` management, and a live **Test** button.
- **Top-Left Character Hover Preview Card**:
  - Hovering over any character's name or avatar displays a foreground card showing their 76×76 profile pic (including Horizon Portraits), bold gender-colored name, status, gender, Friend/Bookmark/Chat Op badges, memo, and full BBCode status text.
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
