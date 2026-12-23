#!/usr/bin/env bash
# One-command Feather release script (run from your Linux PC).
# 1. Creates the git tag (if not already present) and pushes main + tag to origin
#    (which triggers GitHub Actions for Linux AppImage + Windows x86_64).
# 2. Pings your Mac over LAN SSH to build the Universal macOS .app and upload it
#    (plus its SHA-256 entry) to the same GitHub Release.
#
# Config: create horizon-rs/.release.local.env (gitignored) with:
#   MAC_SSH="youruser@your-mac.local"
#   MAC_REPO_DIR="~/Feather"
#
# Usage:
#   bash scripts/release.sh v0.9.3
#   bash scripts/release.sh v0.9.3 --async     # fire-and-forget on Mac (logs to /tmp/feather-mac-release.log)
#   bash scripts/release.sh v0.9.3 --no-mac    # push to git only, skip Mac ping

set -euo pipefail

TAG="${1:-}"
if [[ -z "$TAG" || "$TAG" != v* ]]; then
  echo "Usage: $0 <vX.Y.Z> [--async] [--no-mac]" >&2
  exit 1
fi
shift || true

ASYNC_MAC=false
SKIP_MAC=false
for arg in "$@"; do
  case "$arg" in
    --async) ASYNC_MAC=true ;;
    --no-mac) SKIP_MAC=true ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$REPO_DIR"

if [[ -n "$(git status --porcelain)" ]]; then
  echo "ERROR: Working tree has uncommitted changes. Commit or stash them before releasing." >&2
  git status -s >&2
  exit 1
fi

if ! git rev-parse "$TAG" >/dev/null 2>&1; then
  echo "==> Creating tag $TAG on HEAD ($(git rev-parse --short HEAD))..."
  git tag "$TAG"
else
  echo "==> Tag $TAG already exists at $(git rev-parse --short "$TAG")."
fi

echo "==> Pushing main and $TAG to origin (triggers Linux & Windows builds on GitHub)..."
git push origin main
git push origin "$TAG"

if [[ "$SKIP_MAC" == "true" ]]; then
  echo "==> --no-mac set; skipping Mac build."
  exit 0
fi

ENV_FILE="$REPO_DIR/.release.local.env"
if [[ -f "$ENV_FILE" ]]; then
  # shellcheck disable=SC1090
  source "$ENV_FILE"
fi

if [[ -z "${MAC_SSH:-}" ]]; then
  echo ""
  echo "Mac SSH target not configured yet!"
  echo "Create $ENV_FILE with:"
  echo '  MAC_SSH="your-mac-user@your-mac.local"'
  echo '  MAC_REPO_DIR="~/Feather"'
  echo ""
  echo "Then re-run or trigger the Mac manually with:"
  echo "  ssh <MAC_SSH> 'cd ~/Feather && git fetch --tags --force && git checkout $TAG && bash scripts/build-macos-release.sh $TAG'"
  exit 1
fi

MAC_REPO_DIR="${MAC_REPO_DIR:-~/Feather}"
REMOTE_CMD="cd $MAC_REPO_DIR && git fetch --tags --force origin && git checkout --force $TAG && bash scripts/build-macos-release.sh $TAG"

echo "==> Pinging Mac ($MAC_SSH) to build & upload macOS Universal release for $TAG..."
if [[ "$ASYNC_MAC" == "true" ]]; then
  ssh -o ConnectTimeout=10 "$MAC_SSH" "nohup bash -lc '$REMOTE_CMD' > /tmp/feather-mac-release-${TAG}.log 2>&1 &"
  echo "==> Mac build triggered in background! Watch logs with:"
  echo "    ssh $MAC_SSH 'tail -f /tmp/feather-mac-release-${TAG}.log'"
else
  ssh -t -o ConnectTimeout=10 "$MAC_SSH" "bash -lc '$REMOTE_CMD'"
fi
