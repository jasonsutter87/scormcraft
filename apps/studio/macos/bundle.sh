#!/bin/sh
# Build the SCORMCraft Mac app: target/mac/SCORMCraft.app (and SCORMCraft.dmg with --dmg).
#
#   apps/studio/macos/bundle.sh [--with-voice] [--dmg] [--install]
#
# --install copies the app to /Applications (replacing the one there), so
# Spotlight, Launchpad and the Finder find it.
#
# The app is the studio with the SCORMCraft server inside it (see
# apps/studio/src/desktop). It keeps its data in
# ~/Library/Application Support/SCORMCraft. --with-voice puts the Kokoro speech
# model (models/kokoro, ~340 MB) inside it; without it the app offers to
# download it. The app is signed ad hoc,
# for this Mac; sharing it needs a Developer ID signature and notarization.
set -e
cd "$(dirname "$0")/../../.."
VOICE=0
DMG=0
INSTALL=0
for a in "$@"; do
  case "$a" in
    --with-voice) VOICE=1 ;;
    --dmg) DMG=1 ;;
    --install) INSTALL=1 ;;
    *) echo "unknown option: $a" >&2; exit 2 ;;
  esac
done
export PATH="$HOME/.cargo/bin:$PATH"

# The player that exported packages ship. Built first, so the program embeds it
# (build.rs), and a build without it is refused: it could not export.
PLAYER=target/dx/scormcraft-player-web/release/web/public
(cd apps/player-web && dx build --platform web --profile player --debug-symbols false --locked)
if [ ! -f "$PLAYER/index.html" ]; then
  echo "error: the course player was not built ($PLAYER/index.html is missing)." >&2
  echo "A SCORMCraft without its player cannot export. Fix the player build (cd apps/player-web && dx build --platform web --profile player --debug-symbols false --locked) and run this again." >&2
  exit 1
fi
cargo build --release --locked -p scormcraft-studio --no-default-features --features desktop

OUT=target/mac
APP=$OUT/SCORMCraft.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/scormcraft-studio "$APP/Contents/MacOS/SCORMCraft"
sed "s/VERSION/$VERSION/g" apps/studio/macos/Info.plist > "$APP/Contents/Info.plist"
cp -R target/dx/scormcraft-player-web/release/web/public "$APP/Contents/Resources/player"
if [ "$VOICE" = 1 ]; then
  mkdir -p "$APP/Contents/Resources/models"
  cp -R models/kokoro "$APP/Contents/Resources/models/kokoro"
fi

# The koala icon (icon-1024.png, from the brand art), at each size macOS wants.
ICONSET=$(mktemp -d)/SCORMCraft.iconset
mkdir -p "$ICONSET"
for base in 16 32 128 256 512; do
  sips -z $base $base apps/studio/macos/icon-1024.png --out "$ICONSET/icon_${base}x${base}.png" >/dev/null
  sips -z $((base * 2)) $((base * 2)) apps/studio/macos/icon-1024.png --out "$ICONSET/icon_${base}x${base}@2x.png" >/dev/null
done
iconutil -c icns -o "$APP/Contents/Resources/SCORMCraft.icns" "$ICONSET"

codesign --force --deep --sign - "$APP"
echo "built $APP"

if [ "$DMG" = 1 ]; then
  rm -f "$OUT/SCORMCraft.dmg"
  hdiutil create -volname SCORMCraft -srcfolder "$APP" -ov -format UDZO "$OUT/SCORMCraft.dmg" >/dev/null
  echo "built $OUT/SCORMCraft.dmg"
fi

if [ "$INSTALL" = 1 ]; then
  rm -rf "/Applications/SCORMCraft.app"
  ditto "$APP" "/Applications/SCORMCraft.app"
  # Tell Launch Services, so Spotlight and Launchpad list it now.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/SCORMCraft.app"
  echo "installed /Applications/SCORMCraft.app"
fi
