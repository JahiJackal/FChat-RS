# Feather Architecture

Feather is a native Rust F-Chat 2.0 desktop client built with `egui`/`eframe` and `tokio`.

## Workspace Crates

Dependencies flow strictly downward:

```text
horizon-ui        (binary: `feather` — egui/eframe UI, rendering, media cache, modals)
   └── fchat-core      (WebSocket sessions, shared server state, conversations, commands, ad coordinator)
        ├── fchat-storage   (JSON settings, Horizon-compatible binary logs, v2 zip backups, credentials)
        ├── fchat-bbcode    (BBCode AST parser, sanitization, notification stripping)
        └── fchat-protocol  (F-Chat 2.0 WebSocket wire commands, F-List REST API, site session, types)
```

- **`crates/fchat-protocol`**: Wire codecs (`ServerCommand`, `ClientCommand`), F-List API client (`ApiClient`), `Character`/`Channel` types, Horizon portrait & name-color extractors, F-List site notification/note counter.
- **`crates/fchat-bbcode`**: Pure BBCode parser (`BBCodeParser::chat()` / `standard()`), unaccepted-tag hiding, safe truncation, notification text stripping.
- **`crates/fchat-storage`**: `GeneralSettings`, `CharacterSettings`, `CustomVisualiserPreset`, Horizon-compatible binary log reader/writer (`logs.rs`), two-way Horizon v2 `.zip` backup import/export (`backup.rs`), credential storage.
- **`crates/fchat-core`**:
  - `session.rs`: Per-character `ChatSession` (WebSocket task, conversations, per-character friends/ignores, log persistence, notifications).
  - `shared_state.rs`: `SharedServerState` — cross-tab shared online `characters` table and bounded `user_ads` cache (deduplicated across channels, max 4 distinct ads/sender, 600 senders, 4h TTL).
  - `conversation.rs`: `Conversation` ring buffers (`MAX_RING_MESSAGES = 500`), highlight matching, unread tracking.
  - `ads.rs`: `ChannelAdRunner` and cross-tab `GlobalAdCoordinator` (7.5s minimum spacing).
- **`crates/horizon-ui`**:
  - `app.rs`: `HorizonApp` (main `eframe::App::update` loop, tabs, top bar, sidebars, chat feed, input bar, background task dispatcher).
  - `chat/`: Modular chat UI (`widgets.rs`, `eicon_picker.rs`).
  - `bbcode/` & `bbcode_render.rs` & `bbcode_select.rs`: Inline `LayoutJob` batching, drag-selection with exact BBCode + eicon reconstruction, measurement hover conversions.
  - `cache/evict.rs` & `media.rs`: Two-tier (RAM + disk) media/avatar/eicon/video cache with priority fetch queue (newest visible message first) and hybrid tiered idle-TTL + 180 MB byte-budget LRU eviction.
  - `visualiser/`: Measurement visualiser (`stage.rs`, `sidebar.rs`, `preset_cache.rs`) plus `visualize_modal.rs`, `visualize_presets.rs`, `svg_silhouettes.rs`, `unit_convert.rs`.
  - `hover_card.rs`: Click-through character hover preview card.
  - `modals.rs`, `settings_modal.rs`, `search_modal.rs`, `status_modal.rs`, `backup_modal.rs`, `log_viewer_modal.rs`, `guestbook_tab.rs`, `friend_modal.rs`, `char_select.rs`.
  - `audio.rs`, `spellcheck.rs`, `updater.rs`, `uploader.rs`, `theme.rs`, `fonts.rs`.

## Shared vs. Per-Character State

When multiple character tabs are open (up to 3):
- **Shared once on `HorizonApp`**:
  - `shared_servers: HashMap<String, SharedServerState>` (keyed by server host): online `characters` map and `user_ads` cache. Only marks characters offline when the *last* connected tab on that host disconnects.
  - `images: ImageCache` (decoded GPU textures + disk cache metadata).
  - `profiles`, `memos`, `mappings`, `eicon_index`, `ad_coordinator`, `general` settings.
- **Per-character on `ChatSession`**:
  - `own_character`, `channels` (joined rooms & members), `channel_convs`, `private_convs`, `console`.
  - `character_friend_list` & `character_friends_set` (O(1) `sess.is_character_friend(name)`), `friend_sources` (for `"★ Friend of <characters>"`), `ignore_list`, `char_settings`, `pending_notifications`.

## UI & Event Loop Flow

1. Background Tokio tasks send results via `mpsc::UnboundedSender<BgResult>` (REST API, backups, updates, site counts) or `WsEvent` (per-tab WebSocket).
2. `HorizonApp::update()` drains `bg_rx`, ticks each connected `ChatSession` (`sess.tick(&self.general, tab_focused)`), dispatches sounds/desktop notifications + `ViewportCommand::RequestUserAttention`, and updates the window title unread badge.
3. Sub-views and modals emit `ModalAction` / `BBCodeAction` values rather than mutating `HorizonApp` directly; `app.rs` processes those actions centrally.

## Key Invariants & Gotchas

- **Click-through hover cards (`hover_card.rs`)**: `egui::Area::interactable(false)` and `Ui::new(Order::Tooltip)` still register `WidgetRect`s that can swallow clicks or cause hover-blinking. Keep hover cards painted purely via `ctx.layer_painter(LayerId::new(Order::Tooltip, ...))`.
- **Inline BBCode layout (`bbcode/inline_layout.rs`)**: Consecutive inline styled runs (`[b]`, `[i]`, `[color]`, etc.) must be batched into a single `LayoutJob` so closing tags never cause spurious line breaks while preserving drag-select BBCode reconstruction.
- **On-demand Visualiser presets (`visualiser/preset_cache.rs`)**: Custom preset textures load lazily only while the Visualiser modal or **Settings → Visualiser** tab is open, and are purged immediately on close so presets use 0 RAM/VRAM while chatting.
- **Linux saved passwords (`fchat-storage/src/settings.rs`)**: `keyring` with `linux-native` uses volatile kernel `keyutils` cleared on reboot; Linux credentials always persist to an owner-only (`0600`) `.cred_<account>` file in `data_dir`.
- **Horizon compatibility**: Keep binary chat log format, v2 `.zip` backups, and legacy `fchat-rs`/`horizon-rs` data-directory fallbacks 100% compatible.
