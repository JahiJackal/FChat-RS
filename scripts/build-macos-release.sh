#!/usr/bin/env bash
# Runs ON THE MAC (locally or triggered over SSH by scripts/release.sh).
# Checks out the given release tag, builds the Universal macOS Feather.app
# (Apple Silicon + Intel), uploads it to the GitHub Release, and updates SHA256SUMS.txt.
#
# Usage:
#   bash scripts/build-macos-release.sh v0.9.3 [--no-upload] [--create-release]

set -euo pipefail

# Ensure Homebrew, Cargo, and local binaries are on PATH even in non-login SSH shells.
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"

TAG="${1:-}"
if [[ -z "$TAG" ]]; then
  echo "Usage: $0 <tag> [--no-upload] [--create-release]" >&2
  exit 1
fi
shift || true

NO_UPLOAD=false
CREATE_RELEASE=false
for arg in "$@"; do
  case "$arg" in
    --no-upload) NO_UPLOAD=true ;;
    --create-release) CREATE_RELEASE=true ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_DIR"

echo "==> [macOS] Fetching tags and checking out $TAG..."
git fetch --tags --force origin
git checkout --force "$TAG"

echo "==> [macOS] Ensuring Rust targets (aarch64-apple-darwin + x86_64-apple-darwin)..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin

echo "==> [macOS] Running unit tests..."
cargo test --workspace

echo "==> [macOS] Building Apple Silicon (arm64) release binary..."
cargo build --release --target aarch64-apple-darwin

echo "==> [macOS] Building Intel (x86_64) release binary..."
cargo build --release --target x86_64-apple-darwin

CLEAN_VER="$(echo "${TAG#v}" | grep -oE '^[0-9]+(\.[0-9]+){0,2}' || true)"
CLEAN_VER="${CLEAN_VER:-0.0.0}"
ZIP_NAME="Feather-${TAG}-macos-universal.zip"

echo "==> [macOS] Packaging Universal Feather.app -> $ZIP_NAME..."
rm -rf Feather.app Feather.iconset "$ZIP_NAME"
mkdir -p Feather.app/Contents/MacOS Feather.app/Contents/Resources

lipo -create \
  target/aarch64-apple-darwin/release/feather \
  target/x86_64-apple-darwin/release/feather \
  -output Feather.app/Contents/MacOS/feather
chmod +x Feather.app/Contents/MacOS/feather

mkdir -p Feather.iconset
for sz in 16 32 128 256 512; do
  sips -z "$sz" "$sz" assets/icon.png --out "Feather.iconset/icon_${sz}x${sz}.png" >/dev/null
  sz2=$((sz * 2))
  sips -z "$sz2" "$sz2" assets/icon.png --out "Feather.iconset/icon_${sz}x${sz}@2x.png" >/dev/null
done
iconutil -c icns Feather.iconset -o Feather.app/Contents/Resources/Feather.icns
rm -rf Feather.iconset

cat > Feather.app/Contents/Info.plist <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Feather</string>
  <key>CFBundleDisplayName</key>
  <string>Feather</string>
  <key>CFBundleIdentifier</key>
  <string>net.feather.fchat</string>
  <key>CFBundleVersion</key>
  <string>${CLEAN_VER}</string>
  <key>CFBundleShortVersionString</key>
  <string>${CLEAN_VER}</string>
  <key>CFBundleExecutable</key>
  <string>feather</string>
  <key>CFBundleIconFile</key>
  <string>Feather</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - Feather.app
ditto -c -k --sequesterRsrc --keepParent Feather.app "$ZIP_NAME"

MAC_SHA="$(shasum -a 256 "$ZIP_NAME" | awk '{print $1}')"
echo "==> [macOS] Built $ZIP_NAME (sha256: $MAC_SHA)"

if [[ "$NO_UPLOAD" == "true" ]]; then
  echo "==> [macOS] --no-upload set; done!"
  exit 0
fi

if ! command -v gh >/dev/null 2>&1; then
  echo "ERROR: GitHub CLI (gh) is not installed on this Mac. Install with: brew install gh && gh auth login" >&2
  exit 1
fi

# Wait for GitHub Actions (Linux + Windows) to create the GitHub Release, or create it if requested.
if ! gh release view "$TAG" >/dev/null 2>&1; then
  if [[ "$CREATE_RELEASE" == "true" ]]; then
    echo "==> [macOS] Creating GitHub Release $TAG..."
    gh release create "$TAG" --title "Feather $TAG" --generate-notes
  else
    echo "==> [macOS] Waiting for GitHub Actions to publish release $TAG..."
    WAIT_SECS=0
    MAX_WAIT=900
    until gh release view "$TAG" >/dev/null 2>&1; do
      if (( WAIT_SECS >= MAX_WAIT )); then
        echo "ERROR: Timed out waiting for GitHub Release $TAG after ${MAX_WAIT}s." >&2
        echo "Re-run with --create-release or once Actions finishes." >&2
        exit 1
      fi
      sleep 15
      WAIT_SECS=$((WAIT_SECS + 15))
      echo "    ...still waiting (${WAIT_SECS}s)"
    done
  fi
fi

echo "==> [macOS] Uploading $ZIP_NAME to GitHub Release $TAG..."
gh release upload "$TAG" "$ZIP_NAME" --clobber

# Merge macOS SHA-256 into SHA256SUMS.txt so the in-app macOS self-updater verifies checksums.
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
if gh release download "$TAG" --pattern "SHA256SUMS.txt" --dir "$TMP_DIR" >/dev/null 2>&1; then
  grep -vF "  $ZIP_NAME" "$TMP_DIR/SHA256SUMS.txt" > "$TMP_DIR/SHA256SUMS.new" || true
else
  : > "$TMP_DIR/SHA256SUMS.new"
fi
echo "${MAC_SHA}  ${ZIP_NAME}" >> "$TMP_DIR/SHA256SUMS.new"
mv "$TMP_DIR/SHA256SUMS.new" "$TMP_DIR/SHA256SUMS.txt"

echo "==> [macOS] Updating SHA256SUMS.txt on GitHub Release $TAG..."
gh release upload "$TAG" "$TMP_DIR/SHA256SUMS.txt" --clobber

echo "==> [macOS] Release $TAG updated with $ZIP_NAME and SHA256SUMS.txt!"
