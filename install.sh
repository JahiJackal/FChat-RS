#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$SCRIPT_DIR/target/release/feather"
SVG_SRC="$SCRIPT_DIR/assets/icon.svg"
PNG_SRC="$SCRIPT_DIR/assets/icon.png"

BIN_DST="$HOME/.local/bin/feather"
ICON_ROOT="$HOME/.local/share/icons/hicolor"
APP_DIR="$HOME/.local/share/applications"
DESKTOP_DST="$APP_DIR/feather.desktop"

DEV_MODE=false
if [[ "${1:-}" == "--dev" ]]; then
  DEV_MODE=true
fi

if [[ "$DEV_MODE" == "true" ]]; then
  echo "Building Feather (release + dev-tools)..."
  cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --release --features dev-tools
elif [[ ! -x "$BIN_SRC" ]]; then
  echo "Release binary not found at $BIN_SRC — building it now..."
  cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --release
fi

mkdir -p "$HOME/.local/bin" "$APP_DIR" \
  "$ICON_ROOT/scalable/apps" \
  "$ICON_ROOT/48x48/apps" \
  "$ICON_ROOT/64x64/apps" \
  "$ICON_ROOT/128x128/apps" \
  "$ICON_ROOT/256x256/apps" \
  "$ICON_ROOT/512x512/apps"

install -Dm755 "$BIN_SRC" "$BIN_DST"
install -Dm644 "$SVG_SRC" "$ICON_ROOT/scalable/apps/feather.svg"

if command -v rsvg-convert >/dev/null 2>&1; then
  for sz in 48 64 128 256 512; do
    rsvg-convert -w "$sz" -h "$sz" "$SVG_SRC" -o "$ICON_ROOT/${sz}x${sz}/apps/feather.png"
  done
else
  install -Dm644 "$PNG_SRC" "$ICON_ROOT/256x256/apps/feather.png"
fi

cat > "$DESKTOP_DST" <<EOF
[Desktop Entry]
Type=Application
Name=Feather
GenericName=F-Chat Client
Comment=Lightweight Native Rust F-Chat Client
Exec=$BIN_DST
Icon=feather
Terminal=false
Categories=Network;Chat;InstantMessaging;
Keywords=feather;fchat;flist;horizon;chat;rp;
StartupWMClass=feather
StartupNotify=true
EOF

chmod 644 "$DESKTOP_DST"

# Clean up old F-Chat RS / Horizon-RS desktop entries so the launcher doesn't show duplicates
rm -f "$APP_DIR/horizon-rs.desktop" "$HOME/.local/bin/horizon-rs" \
      "$APP_DIR/fchat-rs.desktop" "$HOME/.local/bin/fchat-rs"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$ICON_ROOT" >/dev/null 2>&1 || true
fi

echo "Installed Feather desktop app:"
echo "  Binary:  $BIN_DST"
echo "  Desktop: $DESKTOP_DST"
echo "  Icons:   $ICON_ROOT/*/apps/feather.*"
