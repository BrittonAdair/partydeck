#!/bin/bash
# Build PartyDeck and lay out a ready-to-run folder for Gaming Mode.
#
#   ./build-local.sh
#
# Output: ~/Downloads/partydeck-dev (override with PARTYDECK_OUT=/some/path).
# The build it replaces is kept next to it as <folder>.previous.
set -euo pipefail

die() { echo "ERROR: $*" >&2; exit 1; }

cd "$(dirname "$(realpath "$0")")"
OUT="$(realpath -m "${PARTYDECK_OUT:-$HOME/Downloads/partydeck-dev}")"
TARGET="${CARGO_TARGET_DIR:-target}/release"
STAGE="$OUT.staging"
PREV="$OUT.previous"
MARKER="BUILD_INFO.txt"   # only folders containing this file are ever replaced

# Everything PartyDeck needs from the build. It looks for bin/ and res/ beside
# its own executable. gamescope-kbm is left out: we don't build or use it.
FILES=(
    partydeck
    bin/umu-run
    res/splitscreen_kwin.js
    res/splitscreen_kwin_vertical.js
    res/goldberg/linux32/steamclient.so
    res/goldberg/linux64/steamclient.so
    res/goldberg/win/steamclient.dll
    res/goldberg/win/steamclient64.dll
    res/goldberg/win/GameOverlayRenderer.dll
    res/goldberg/win/GameOverlayRenderer64.dll
)

# --- Safety checks, before spending time building ---
for dir in "$OUT" "$STAGE" "$PREV"; do
    if [ -e "$dir" ] && [ ! -f "$dir/$MARKER" ]; then
        die "$dir exists but wasn't made by this script; not touching it."
    fi
done
for exe in /proc/[0-9]*/exe; do
    if [ "$(readlink "$exe" 2>/dev/null || true)" = "$OUT/partydeck" ]; then
        die "PartyDeck is running from $OUT. Close it first."
    fi
done

# --- Build ---
command -v cargo >/dev/null || PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || die "cargo not found; install Rust with rustup."
cargo build --release -F download_deps

# --- Check every file before changing anything ---
missing=()
for f in "${FILES[@]}"; do
    [ -s "$TARGET/$f" ] || missing+=("$f")
done
if [ "${#missing[@]}" -gt 0 ]; then
    printf '  missing: %s\n' "${missing[@]}" >&2
    die "build is incomplete; $OUT was left unchanged."
fi

# --- Lay out the new folder beside the old one ---
rm -rf "$STAGE"
mkdir -p "$STAGE"
{
    echo "built:  $(date '+%Y-%m-%d %H:%M:%S')"
    echo "commit: $(git describe --always --dirty)"
} > "$STAGE/$MARKER"
for f in "${FILES[@]}"; do
    install -D -m 755 "$TARGET/$f" "$STAGE/$f"
done
install -m 644 LICENSE "$STAGE/LICENSE"
install -m 644 COPYING.md "$STAGE/thirdparty.txt"

# Same command as res/GamingModeLauncher.sh, but works from any directory.
cat > "$STAGE/PartyDeck-Dev.sh" <<'LAUNCHER'
#!/bin/bash
cd "$(dirname "$(realpath "$0")")" || exit 1
./partydeck --kwin --fullscreen > log.txt 2>&1
LAUNCHER
chmod 755 "$STAGE/PartyDeck-Dev.sh"

# --- Swap it in, keeping the old build for rollback ---
if [ -e "$OUT" ]; then
    rm -rf "$PREV"
    mv "$OUT" "$PREV"
fi
mv "$STAGE" "$OUT"

echo
echo "Ready: $OUT"
cat "$OUT/$MARKER"
