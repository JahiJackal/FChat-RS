# Changelog

All notable changes to **Feather** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.9.2] - 2026-12-22

### Added
- **In-App Self-Updater (`updater/install.rs`, `updater/mod.rs`, `.github/workflows/release.yml`)**:
  - One-click **⬇ Download & Install** inside the Update Available modal for Linux AppImage and Windows `.zip` builds, with a live download progress bar, automatic pre-update settings backup, SHA-256 verification against `SHA256SUMS.txt`, atomic binary swap, and **↻ Restart Feather Now** (with a connected-character warning).
  - Periodic background update checks every 4 hours while Feather stays open.
- **Selectable Emoji Styles (`emoji/`, `settings_modal.rs`)**:
  - Added **Settings → Appearance → Emoji Style** with **Microsoft Fluent (Flat)** as the default, plus **Microsoft Fluent (3D)**, **Twemoji**, **Google Noto Color**, **OpenMoji Color**, **OpenMoji Black (Tinted)**, and **Noto Emoji (Monochrome)**, with on-demand disk caching and a live 12-emoji preview strip.
  - Inline color emojis render across chat, ads, profiles, statuses, guestbooks, logs, Mark prefixes, and Mark quick-emoji buttons while preserving exact Unicode copy/selection.
- **Per-Conversation Media Embed Toggle (`ConversationSettings`, `modals.rs`)**:
  - Added **Inline media embeds** (`Default` / `Enable` / `Disable`) in Conversation Settings for both DMs and channels.
- **Darkened Connection & Reconnect Overlay (`chat/connecting_overlay.rs`)**:
  - Darkens the chat workspace (keeping the top tab bar interactive) with a smooth rotating arc spinner while connecting, and shows a **⚠ Connection Failed** warning with error details, a live second-by-second retry countdown, progress bar, and **↻ Retry Now** / **Characters** buttons when reconnecting or disconnected.

### Changed
- **Redesigned Edge-to-Edge Chat Embeds (`media_ui.rs`)**:
  - Enlarged inline media embeds to up to `560×460` with zero inner padding so media fills the rounded card edge-to-edge, with smooth hover-only floating icon buttons (`↗` Open in browser, `✕` Hide embed) and a subtle resolution/video badge.
- **Cleaner Left Sidebar Header Layout (`app.rs`)**:
  - Moved global sidebar actions (**Quick Jump**, **Recent Conversations**, **Mark All Read**) into a centered, evenly spaced row below **Console**, and fixed single-row header layouts for **Private Messages** and **Channels** so titles never clip into action buttons at any sidebar width.

### Fixed
- **Full-Resolution Chat Media Embeds (`media.rs`)**:
  - Raised `MAX_EMBED_DIM` from `720px` to `2048px` with `Lanczos3` scaling for static images (keeping multi-frame animated GIFs at `720px`), eliminating blurry downscaled embeds and lightboxes.

---

## [0.9.1] - 2026-12-22

### Added
- **Vanish (`chat/vanish_modal.rs`)**:
  - Right-click any character → **◌ Vanish this user** (with confirmation dialog) to softly hide their RP ads, online/member/friends list entries, and Character Search results across all characters without blocking them. Their PMs and public channel chat remain visible with a distinct `◌ ` symbol and dusty-violet name color.
- **Mark / Global Bold Name Prefixes (`chat/prefix_modal.rs`, `theme.rs`)**:
  - Right-click any character → **🏷 Mark this user...** to add a custom bold prefix (supporting Unicode text and emojis, stripping eicons) that appears before their name everywhere across all characters (chat, PM headers, sidebars, user lists, hover cards, profiles, guestbooks, search, logs, and `[user]` tags).
- **Per-Character & Global EIcon Pinning (`chat/eicon_picker.rs`, `fchat-storage/src/backup.rs`)**:
  - Right-clicking any eicon now offers both **Pin for this character** and **Pin for all characters**, with direct two-way Horizon backup import/export for per-character pins.
- **New Themes (`theme.rs`, `fchat-storage/src/settings.rs`)**:
  - Added **True Pure Dark** (true `#000000` OLED black backgrounds) and the full Catppuccin family: **Catppuccin Latte**, **Catppuccin Frappé**, and **Catppuccin Macchiato** alongside **Catppuccin Mocha**.
- **Profile-Only BBCode Tags (`fchat-bbcode`, `bbcode_render.rs`)**:
  - Implemented `[center]`, `[right]`, `[indent]`, `[collapse]`, and refined `[big]` (`1.45×`) for profiles while keeping chat messages left-aligned.

### Changed
- **In-Conversation Status Cards (`chat/status_card.rs`)**:
  - Status changes, sign-ins, and sign-outs in conversations now render as distinct themed cards that cannot be mistaken for regular chat messages.
- **Modernized Ad Center & Ad Launcher (`ads/`)**:
  - Rebuilt the Ad Center and Ad Launcher with Feather's modern UI style, full BBCode formatting toolbar, live preview, and rendered BBCode ad cards.
- **Centered Character Selection (`char_select.rs`)**:
  - Centered the character selection grid inside a clean 75%-width card.

### Fixed
- **ShareX `.sxcu` Uploader (`uploader/sxcu.rs`, `uploader/mod.rs`)**:
  - Added full `Body` mode support (`Binary`, `MultipartFormData`, `FormURLEncoded`, `JSON`, `None`), ShareX template variable expansion (`{filename}`, `$filename$`, `{filename_without_ext}`, `{ext}`, `{random:...}`, `{alphanumeric:N}`, `{hex:N}`, `{uuid}`, `{header:...}`, etc.), `Parameters` query params, custom `Content-Type` preservation, and unique clipboard filenames (`clipboard-<id>.<ext>`).
- **Ad Center Card Buttons (`ads/center.rs`)**:
  - Fixed click hit-testing so Duplicate and Delete buttons on individual ad cards respond reliably.
- **Vanish & Mark Modal Sizing (`chat/vanish_modal.rs`, `chat/prefix_modal.rs`)**:
  - Added generous dimensions and pinned footer buttons above a bounded scroll area so action buttons never clip at the bottom.

---

## [0.9.0] - 2026-12-21

### Added
- **Cross-Tab Shared Server State (`fchat-core/src/shared_state.rs`)**:
  - Multiple open character tabs on the same F-Chat server now share a single online `characters` table and a single bounded `user_ads` cache (deduplicated across all channels, capped at 4 distinct ads per character and 600 senders with a 4-hour TTL), cutting multi-tab RAM usage significantly while keeping per-character friend lists isolated.
  - The **View Ads** modal now shows all channels an ad was posted in as clickable jump links.
- **Taskbar Flashing & Unread Window Title Badge (`app.rs`, `audio.rs`)**:
  - Background notifications now trigger native taskbar flashing on both Linux (`_NET_WM_STATE_DEMANDS_ATTENTION` / `xdg_activation_v1`) and Windows (`FlashWindowEx`), clearing automatically on focus.
  - Dynamically updates the window title with unread indicators (`(N) Feather` / `• Feather` / `Feather`) and attaches Feather's icon and desktop entry hint to Linux desktop notifications.
- **Open-Source Collaboration & Documentation**:
  - Added GNU GPL-3.0 `LICENSE`, `ARCHITECTURE.md`, `CONTRIBUTING.md`, `CLAUDE.md`, `rustfmt.toml`, GitHub PR/Issue templates, and enforced `RUSTFLAGS: -D warnings` in CI.

### Changed
- **Streamlined EIcon Picker (`chat/eicon_picker.rs`)**:
  - Replaced the separate `"By name:"` bar and redundant tabs with a single unified search bar that shows **Pinned** eicons by default and searches immediately as you type (exact match first, including unindexed names).
  - **Shift + Left-click** inserts an eicon without closing the picker so you can insert multiple eicons in sequence.
- **On-Demand Visualiser Presets & Real BBCode URLs (`visualiser/preset_cache.rs`, `visualize_presets.rs`)**:
  - Custom Visualiser presets now load lazily only while the Visualiser or **Settings → Visualiser** is open, and immediately unload from RAM/VRAM on close.
  - Presets can now be created with just an Image URL (no local file required), existing presets have an inline editable `URL:` field in Settings, and `Copy BBCode` requires a real `http://`/`https://` URL instead of copying an `[url=IMAGE_URL]` placeholder.

---

## [0.8.5] - 2026-12-21

### Added
- **Cross-Character Friend Indicators (`hover_card.rs`, `fchat-core/src/session.rs`)**:
  - Cached account-wide friend pairs so hovering over a character who is friends with another one of your characters displays **`★ Friend of <characters>`** directly on the hover card.
- **Windows Wine Testing Setup (`run-wine.sh`, `.cargo/config.toml`)**:
  - Added MinGW cross-compilation config (`x86_64-pc-windows-gnu`) and a `run-wine.sh` helper script to build and launch `feather.exe` in Wine with a portable `feather-data/` directory.

### Changed
- **Memory Management (`cache/evict.rs`, `media.rs`)**:
  - Added hybrid tiered idle-TTL eviction (10 minutes for heavy assets `>= 512 KB`, 60 minutes for small assets) combined with a 180 MB byte-budget LRU ceiling to keep long-running RAM usage low.
- **GitHub Repository Migration (`updater.rs`, `visualize_presets.rs`)**:
  - Pointed the built-in GitHub Releases update checker and HTTP user-agents to `JahiJackal/Feather`.

### Fixed
- **Click-Through Hover Cards (`hover_card.rs`)**:
  - Rewrote character hover cards to paint purely via `ctx.layer_painter(LayerId::new(Order::Tooltip, ...))` so mouse clicks pass cleanly through to underlying names, tabs, and buttons without ever blocking interaction.

---

## [0.8.4] - 2026-12-20

### Changed
- **Rebranded to Feather**:
  - Renamed the application, binary (`feather`), desktop entry, window titles, and release artifacts to **Feather** with a new pearl-white feather icon on a twilight-indigo to sky-cyan badge.
  - Preserves 100% backwards compatibility with existing `fchat-rs` and `horizon-rs` data directories, saved passwords, and Horizon backups.
- **Measurement Visualiser Upgrades (`visualiser/stage.rs`, `visualiser/sidebar.rs`)**:
  - Enlarged the Visualiser modal to match the Profile screen's 92% viewport dimensions.
  - Preserved exact natural aspect ratios for every SVG and picture (uniformly scaling the vertical ruler when wide items need horizontal room instead of squishing them).
  - Made all left-sidebar categories collapsible, added a collapsible **Add Input** menu (supporting custom name, height/unit, shape/preset, and optional custom image URL), and added **Copy BBCode** buttons (`[url=...]Visualiser: <size>[/url]`) for custom presets.
- **Chat UX & Polish (`chat/widgets.rs`)**:
  - Added clear hover feedback on clickable character names (hand cursor, smoothly animated tinted pill, and underline).
  - `/me` posts now render `<person>` inline before the action message in bold-italic sender color inside the same wrapped line.
  - Added subtle bottom breathing room below the newest message with a smooth, theme-blended quadratic gradient typing indicator bar (no hard dividing edge).
  - Recent Conversations modal now stays open when clicking **Open PM** / **Join** so you can open multiple conversations in quick succession.
  - Left-sidebar PM hover cards now show conversation-appropriate actions (`Left-click: Open Conversation • Middle-click: Close • Drag: Reorder`).
  - Disabled click-and-drag scrolling in chat and log feeds so dragging with a mouse cleanly selects text.

### Fixed
- **Inline BBCode Line Breaks (`bbcode/inline_layout.rs`)**:
  - Batched consecutive inline styled text nodes (`[b]`, `[i]`, `[u]`, `[s]`, `[color]`, `[big]`, `[small]`, `[sub]`, `[sup]`) into a single `LayoutJob`, eliminating spurious line breaks after closing formatting tags while preserving exact BBCode drag-selection.
- **Linux Saved Password Persistence Across Reboots**:
  - Saved passwords on Linux now always persist to an owner-only (`0600`) file in `data_dir` (and automatically backfill from the volatile kernel `keyutils` session keyring), fixing password prompts after every reboot.

---

## [0.8.3] - 2026-12-20

### Added
- **Two-Way Imperial ↔ Metric Hover Conversions (`unit_convert.rs`)**:
  - Hovering over measurements in chat, profiles, ads, status messages, guestbooks, logs, and Profile Info fields automatically displays live conversions (`1'6"`, `5 ft 10 in`, `1m50cm`, `180 cm`, `1.75 m`, `25 mm`, `150 lbs`, `70 kg`, etc.).
- **Measurement Visualiser Modal (`visualize_modal.rs`, `svg_silhouettes.rs`)**:
  - Right-click any length measurement to open **`📏 Visualise`**, rendering crisp anti-aliased black SVG silhouettes on a white comparison stage with dual Metric & Imperial scale markings and a dashed target height guide.
  - Contextual character/field naming (e.g., `Alice's Height`, `Bob's Penis Length`) and automatic shape inference based on profile field and character gender.
  - 24 smooth anti-aliased SVG silhouettes spanning target shapes (Human Male/Female, Cylinder, Box/Pillar, Sphere) and reference objects (soda cans & bottles, smartphone, cat, ruler, baseball bat, sedan, average male/female, doorway, school bus, elephant, giraffe, 2-story house, Statue of Liberty, Big Ben, Great Pyramid, Eiffel Tower, Empire State Building, Burj Khalifa).
- **Custom Visualiser Presets in Settings (`visualize_presets.rs`, `settings_modal.rs`)**:
  - Added a **Visualiser** tab in Settings to add custom presets with a name, height (`cm`, `m`, `in`, `ft`), and a **PNG or SVG** image (with live thumbnail preview, automatic transparent-border trimming for accurate height scaling, and Delete support).
  - Custom presets appear in both the comparison checklist and the **Your Measurement Shape** selector.
- **Share Visualiser to Clipboard**:
  - Added a **Share (Copy Image)** button above the comparison stage that captures and crops the white comparison chart and copies it directly to the OS clipboard (Wayland `wl-copy`, X11 `xclip`, and cross-platform `arboard`).
- **Clickable `[url=...]Visualiser: <size>[/url]` Tags**:
  - Clicking any `[url=<image>]Visualiser: <size>[/url]` (or `Visualizer: <size>`) link in profiles or messages opens the Visualiser using that measurement and linked image (`.webp`, `.png`, `.jpg`, `.gif`, or `.svg`), and offers a one-click **`+ Save as Preset`** bar right above the stage.

---

## [0.8.2] - 2026-12-19

### Added
- **Profile Guestbook Tab (`guestbook_tab.rs`, `fchat-protocol/src/api.rs`)**:
  - Added a paginated **Guestbook** tab on the Profile screen (matching Horizon's `character-guestbook.php` flow, shown for characters with guestbook enabled) with top & bottom Previous/Next/Refresh controls, clickable poster avatars & gender-colored names, `(Private)`/`(Unapproved)` badges, full standard BBCode post bodies, and accented owner reply cards.
- **Hover Preview on Collapsed Kinks**:
  - Hovering any collapsed kink (custom or stock) with a description on the Profile screen now displays a clean wrapped tooltip with its title and full description text.

### Changed
- **Expand Custom Kinks Only**:
  - The profile kinks toggle button (**Expand Custom Kinks** / **Collapse Custom Kinks**) now expands only custom kinks while leaving stock kinks collapsed unless individually clicked.
- **Profile Header & Sidebar Polish**:
  - Removed the `"Profile: "` prefix from the Profile modal header, made the character's name larger and bolder, and colored it with the character's gender color (or custom Horizon name color override).
  - Removed the duplicate character name below the sidebar avatar and enlarged the profile avatar to fill the sidebar width cleanly (`136–184px`).

### Fixed
- **Horizon-Style Custom Avatar Aspect Ratios**:
  - General UI avatars (`add_avatar_image`) now fit the entire image inside the uniform square slot (`contain`) with zero cropping or distortion.
  - Profile sidebar avatars keep the full sidebar avatar width and scale height proportionally (preserving exact aspect ratios even for tall `1:3`+ portraits without distortion).

---

## [0.8.1] - 2026-12-19

### Added
- **BBCode-Preserving Text & EIcon Selection (`bbcode_select.rs`)**:
  - Drag across formatted text, colors, links, user tags, and `[eicon]`s to highlight them together in real time.
  - Press `Ctrl+C` or right-click (**Copy Selection (BBCode)** / **Copy Full BBCode**) to copy the exact BBCode needed to reproduce the same formatting and eicons when pasted back into chat.
- **Right-Click EIcon Pinning**:
  - Right-clicking any `[eicon]` in chat, profiles, statuses, search results, or logs now offers **`📌 Pin :<name>:`** / **`📌 Unpin :<name>:`** alongside **`📋 Copy [eicon]<name>[/eicon]`**.
- **Full BBCode Log Viewer (`log_viewer_modal.rs`)**:
  - Logs now render full chat-style BBCode (avatars, gender-colored sender names, `[AD]`/`[WARN]`/`[ROLL]`/`[ACTION]` tags, date dividers, eicons, links, spoilers, collapse cards, BBCode selection/copy, and eicon pinning) with viewport-prioritized media loading.

### Changed
- **Noticeable BBCode Dropdown (`[collapse]`) Cards**:
  - `[collapse=Title]` blocks now render as distinct full-width rounded cards with a shaded clickable header strip, accent `▸`/`▾` chevron, accent border when open, hairline divider, and padded interior body.

### Fixed
- **Eliminated 1-Frame Scroll Jumps on Ad Channels**:
  - `ScrollAnchorTracker` now uses same-frame `ctx.request_discard` compensation so height shifts above the viewport never flash a jumped frame before snapping back.
  - Reserved fixed `40×40` loading placeholders for `[icon]` tags and `36×36` / `32×32` placeholders for message sender avatars so loading images never cause line reflow or height jumps.

---

## [0.8.0] - 2026-12-19

### Added
- **Import, Export & Automated Backups Center (`backup_modal.rs`, `fchat-storage/src/backup.rs`)**:
  - Dedicated Settings-style sidebar modal (**Import**, **Export**, **Automated Backups**) accessible from the top bar **Backups** button and **Settings → Logging & Idle**.
  - **100% two-way Horizon v2 compatibility**: exported and automated `.zip` archives include Horizon's exact `manifest.json` (`app: "horizon"`, `includes`, `expectedFiles`), root `settings`, per-character `settings/*` files, and binary `logs/<key>` + `.idx` alongside lossless F-Chat RS native settings.
  - **Automated Backup Scheduler**: configurable backup frequency (`Off`, `Every 6 hours`, `Daily`, `Every 3 days`, `Weekly`, `Monthly`), custom backup folder, automatic retention pruning (`1–50` backups), immediate **Back Up Now** trigger, and one-click **Inspect & Restore** from the recent backups list.
- **Multi-Language Spellcheck Dictionaries (`spellcheck.rs`, `settings_modal.rs`)**:
  - Added a **Spellcheck Languages** section under **Settings → Chat & BBCode** with a direct link to LibreOffice's Hunspell dictionaries, a **+ Add Dictionary (.dic / .aff)...** file picker (auto-pairs sibling `.dic`/`.aff`, supports UTF-8 & Latin-1, and copies into the app's `dictionaries/` folder), and per-language enable/disable toggles alongside built-in **English (US)**.
- **Date Dividers & Non-Today Timestamps (`chat_overlays.rs`)**:
  - Groups (channels) and DMs now render centered date divider pills (`Today`, `Yesterday`, or full calendar date) whenever messages cross a date boundary, and consecutive messages no longer fuse across midnight.
  - Messages from earlier dates automatically include the date in their timestamp across both Modern and Classic layouts.

### Changed
- **Newest-Visible-First Media Fetch Prioritization (`media.rs`)**:
  - `ImageCache` now queues uncached avatars, eicons, and embeds with viewport-aware priorities so the newest visible messages in ad-heavy channels load first, moving upward through the viewport before fetching off-screen history.
- **Redesigned Login Screen (`login_view.rs`)**:
  - Extracted the login screen into a clean, centered elevated card matching the rest of the app and removed the redundant Offline Logs and Backups buttons (already available in the top bar).
- **Profile Screen Button Layout**:
  - Moved the **Refresh (`↻`)** button beside the `◀` / `▶` navigation arrows, moved **Open on Browser** next to the top-right `✕` close button, and placed **Bookmark** + **Friend** on the opposite end of the `Overview` / `Info` / `Images` tab bar.
- **Top Bar**: Renamed the top bar **Import Backup** button to **Backups**.

### Fixed
- **Spellcheck Word-Completion Timing**:
  - Misspelled words are no longer underlined red while you are still typing or editing them; they are flagged immediately once finished with a space, punctuation, newline, or after moving the cursor away.
- **Modal Right & Bottom Edge Clipping**:
  - Fixed `show_centered_modal` and the Profile modal so borders, drop shadows, and interior content never clip on the right or bottom edges.
- **Ad-Channel Scroll Stability**:
  - Locked inner feed width (`ScrollBarVisibility::AlwaysVisible`) and added pixel-locked `ScrollAnchorTracker` anchoring so loading eicons and long BBCode ads no longer cause scroll position jank.
- **Character Select & Top Tab Clickability**:
  - Extracted `char_select.rs` so each character card is one full-area clickable button with `.selectable(false)` and `StrokeKind::Inside` borders (eliminating the 1–2px hover shift).
  - Made the entire top character tab (including avatar and padding) clickable to switch tabs while keeping the `×` close button layered cleanly on top in hit-testing.

---

## [0.7.0] - 2026-12-18

### Added
- **Pure-Rust Spellchecking & Classic Right-Click Text Menus (`spellcheck.rs`)**:
  - Bundled the LibreOffice `en_US` Hunspell dictionary powered by `spellbook` (zero C dependencies, background-loaded at startup).
  - Highlights misspelled words in red directly inside chat and status editors while automatically skipping BBCode tags, `[eicon]`/`[icon]`/`[user]`/`[url]`/`[noparse]` bodies, URLs, `/commands`, and acronyms.
  - Right-clicking any text input opens a classic **Cut / Copy / Paste / Select All** menu with up to 6 ranked spelling suggestions and **`+ Add to dictionary`** (persisted in `general_settings.json`); right-clicking chat/profile text offers **Copy**.
  - Added an **Enable spellcheck & red underlines in text inputs** toggle in **Settings → Chat & BBCode**.
- **GitHub Releases Update Checker & Changelog Modal (`updater.rs`)**:
  - Automatically checks GitHub Releases at startup (and on demand via **Settings → Appearance → Check for Updates Now**), sends an OS notification when a new release is available, displays a green **`⬆ Update vX.Y.Z`** pill in the top bar, and opens a formatted in-app **Changelog** modal with **Open Release Page**, **Remind Me Later**, and **Skip This Version**.
- **In-Memory PM Status / Sign-In / Sign-Out Events**:
  - Shows partner sign-ins, sign-outs, and status changes directly inside open DM conversations without ever saving them to disk logs (matching Horizon).
  - Configurable globally in **Settings → Chat & BBCode** and overridable per DM in **Conversation Settings** (`Default` / `Always` / `Never`).

### Changed
- **Wider Settings Modal with Left Category Sidebar (`settings_modal.rs`)**:
  - Redesigned the Settings dialog to be wider (`780–960 × 520–660`) with a dedicated left navigation sidebar (`Appearance`, `Chat & BBCode`, `Notifications & Pings`, `Logging & Idle`, `Image Uploader`) so categories never clip.
- **Character Search UX Improvements**:
  - Opening a Profile (or User Menu) from Character Search keeps **Character Search** open behind it and returns you straight to your search results when closed; starting a DM opens the conversation and closes search cleanly.
  - Removed the redundant top-left hover preview card from the big **Looking for RP** search result cards (kept on compact **Other Statuses** rows).

### Fixed
- **Real F-List Notifications & Notes Counts (`site_session.rs`)**:
  - Syncs true site-wide unread Notifications (`NavigationMessages`) and Notes (`NavigationNotecount`) counts via F-List web session login on connect and every 15 minutes (matching Horizon's `NoteChecker`), with right-click **`↻ Refresh F-List counts`** on the sidebar badges.
- **Unrenderable BBCode Tag Hiding**:
  - Unaccepted/unrenderable BBCode tags such as `[color=#D6E4EF]Hello[/color]` now hide their tag wrappers and render their inner text cleanly instead of leaking raw markup.

---

## [0.6.0] - 2026-12-17

### Added
- **Horizon-Style Multi-Character Friend Management**:
  - Profile button now displays **`+ Friend`** when not friends on any character and a green **`Friend`** button when already friends on at least one of your characters.
  - Clicking opens a dedicated Friend Management modal (`friend_modal.rs`) showing all of your characters who are friends with the user (with avatars, dates, and **Remove**), outgoing pending friend requests (with **Cancel**), incoming friend requests (with **Accept** / **Ignore**), and a character dropdown to send friend requests from additional characters on your account.
- **Modernized Status Switcher (`status_modal.rs`)**:
  - Larger centered layout with rounded status pills (`Online`, `Looking`, `Busy`, `Away`, `DND`), full chat-style BBCode formatting icon toolbar & shortcuts (`Ctrl+B/I/U/S/L/R/O/K/N`, `Ctrl+D` color autocomplete, `Ctrl+V` URL wrapping, `Ctrl+Enter` to submit), non-clickable `bytes / 255` counter overlay, and live BBCode preview.
  - Previous and pinned statuses now render full BBCode in clickable cards with per-entry pin and remove controls.
- **Floating Scroll-to-Bottom Button & Auto-Focus**:
  - Added a fading circular `↓` button in the bottom-right corner of the chat feed whenever scrolled up away from the newest message (`chat_overlays.rs`).
  - Switching into or returning to any DM or group channel now automatically snaps to the most recent message and focuses the chat input box so you can type immediately.

### Changed
- **Deeper Conversation Backlog**: Increased the binary log backlog loaded when opening a DM or joining a channel from **20 → 100** messages.
- **Modular UI Refactoring**: Extracted `hover_card.rs`, `chat_overlays.rs`, `status_modal.rs`, `user_list.rs`, and `friend_modal.rs` out of `app.rs` and `modals.rs`.

### Fixed
- **All Friends Tab Separation**: Separated the Console **All Friends** tab into distinct **CHARACTER FRIENDS**, **OTHER FRIENDS**, and **BOOKMARKS** sections (sorted online-first) instead of mixing bookmarks and friends into `"ALL OTHERS"`.
- **Top-Left Character Hover Card Blinking**: Kept the hover card fixed at the top-left (no more jumping to the right on tall images) and added geometric hover-through fallback (`check_character_hover`) so covering a hovered name never causes the card to blink or lose hover.

---

## [0.5.0] - 2026-12-15

### Added
- **Click-to-Expand Media Lightbox & Right-Click Copy Link**:
  - Left-clicking a DM inline media embed or profile `[img]` inline image now opens an in-app fullscreen darkened **Media Lightbox** with `Fit / 100% / 150% / 200%` zoom, `Copy Link`, `Browser`, and `Close` (`Esc` or click-outside).
  - Right-clicking any `[url]` link, DM embed, profile `[img]`, or profile gallery image (cards, FullView, and lightbox) opens a context menu with **Copy Link** / **Copy Image Link**, **View Full Size** / **View in Lightbox**, and **Open in Browser**.
- **Persistent Drag-and-Drop Sidebar Reordering**:
  - Hold and drag any Private Message card or Channel row (ungrouped or inside a channel group) to reorder with a floating drag ghost pill and accent insertion indicator; disabled drag-to-scroll on the sidebar list so dragging reorders cleanly while mouse wheel and scrollbar scroll normally.
  - Persists custom PM and channel order in `CharacterSettings` (`private_order` / `channel_order`) so conversations snap into your preferred order across restarts and async channel joins.
- **Avatars for All Character Search Results**:
  - **Looking for RP** results keep their larger **56×56** cards with status text, while **Other Statuses** rows now also display compact **28×28** rounded profile pics with corner status dots.

### Changed
- **Modernized Buttons & Hover Animations**:
  - Upgraded buttons and toolbar icon buttons across the app with rounded 7px corners, subtle drop shadows, and smooth hover/press animations.
- **Streamlined Auto-Expanding Chat Input**:
  - Removed the redundant **Send** button (Enter sends, Shift+Enter inserts a newline).
  - Moved the byte/character limit counter into a non-clickable overlay in the bottom-right corner of the input box.
  - Chat input now automatically grows vertically as you type longer posts, up to 3× its base height.
- **Floating Animated Typing Indicator**:
  - DM typing status now renders as a floating frosted pill overlay above the conversation with animated dots instead of pushing the chat input bar down.
- **Modular UI Refactoring**:
  - Extracted media/embed/gallery/lightbox UI into `media_ui.rs`, sidebar conversation cards & drag-and-drop into `sidebar_list.rs`, and the Character Search modal into `search_modal.rs`.

### Fixed
- **Startup Crash (Frame 0 Font Binding)**: Registered the custom `bold` font family and initial theme in `HorizonApp::new` before the first frame renders.
- **Character Search Filter Bar Clipping**: Reserved scrollbar width and switched filter rows to right-to-left button placement so the **Show all** / **Hide** button on Genders, Orientations, Languages, and other categories never clips outside the modal.
- **EIcon Line Vertical Alignment**: Set row `interact_size.y` before entering `horizontal_wrapped` so text before and after `[eicon]` tags centers identically on the same line.
- **Top Bar Character Tab Alignment**: Aligned character tab cards cleanly across the top bar.

---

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
