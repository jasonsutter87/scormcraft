#!/bin/sh
# Build the Podium Mac app: target/mac/Podium.app (and Podium.dmg with --dmg).
#
#   apps/studio/macos/bundle.sh [--with-voice] [--dmg] [--install]
#
# --install copies the app to ~/Applications (replacing the one there), so
# Spotlight, Launchpad and the Finder find it.
#
# The app is the studio with the Podium server inside it (see
# apps/studio/src/desktop). It keeps its data in
# ~/Library/Application Support/Podium. --with-voice puts the Kokoro speech
# model (models/kokoro, ~340 MB) inside it for voiceover generation, which
# also needs espeak-ng (brew install espeak-ng). The app is signed ad hoc,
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

cargo build --release -p podium-studio --no-default-features --features desktop
# The player that exported packages ship.
(cd apps/player-web && dx build --platform web --profile player)

OUT=target/mac
APP=$OUT/Podium.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/podium-studio "$APP/Contents/MacOS/Podium"
sed "s/VERSION/$VERSION/g" apps/studio/macos/Info.plist > "$APP/Contents/Info.plist"
cp -R target/dx/podium-player-web/release/web/public "$APP/Contents/Resources/player"
if [ "$VOICE" = 1 ]; then
  mkdir -p "$APP/Contents/Resources/models"
  cp -R models/kokoro "$APP/Contents/Resources/models/kokoro"
fi

ICONSET=$(mktemp -d)/Podium.iconset
swift apps/studio/macos/icon.swift apps/studio/macos/icon.svg "$ICONSET"
iconutil -c icns -o "$APP/Contents/Resources/Podium.icns" "$ICONSET"

codesign --force --deep --sign - "$APP"
echo "built $APP"

if [ "$DMG" = 1 ]; then
  rm -f "$OUT/Podium.dmg"
  hdiutil create -volname Podium -srcfolder "$APP" -ov -format UDZO "$OUT/Podium.dmg" >/dev/null
  echo "built $OUT/Podium.dmg"
fi

if [ "$INSTALL" = 1 ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/Podium.app"
  ditto "$APP" "$HOME/Applications/Podium.app"
  # Tell Launch Services, so Spotlight and Launchpad list it now.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$HOME/Applications/Podium.app"
  echo "installed $HOME/Applications/Podium.app"
fi
