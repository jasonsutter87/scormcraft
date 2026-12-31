#!/bin/sh
# Build the SCORMCraft Mac app: target/mac/SCORMCraft.app (and SCORMCraft.dmg with --dmg).
#
#   apps/studio/macos/bundle.sh [--universal] [--with-voice] [--dmg] [--install]
#
# --universal makes one app for Apple silicon and Intel, as releases are;
# without it the app is for the processor of this Mac, which builds faster.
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
UNIVERSAL=0
VOICE=0
DMG=0
INSTALL=0
for a in "$@"; do
  case "$a" in
    --universal) UNIVERSAL=1 ;;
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
if [ "$UNIVERSAL" = 1 ]; then
  ARCHS="aarch64 x86_64"
elif [ "$(uname -m)" = arm64 ]; then
  ARCHS=aarch64
else
  ARCHS=x86_64
fi
PROGRAMS=""
for a in $ARCHS; do
  rustup target add "$a-apple-darwin"
  cargo build --release --locked --target "$a-apple-darwin" -p scormcraft-studio --no-default-features --features desktop
  PROGRAMS="$PROGRAMS target/$a-apple-darwin/release/scormcraft-studio"
done

# The speech engine for Intel: Microsoft's own build, the last one they made
# for it. On Apple silicon the engine is inside the program.
ORT=onnxruntime-osx-x86_64-1.23.2
ORT_SHA256=d10359e16347b57d9959f7e80a225a5b4a66ed7d7e007274a15cae86836485a6
case "$ARCHS" in *x86_64*)
  mkdir -p target/ort
  if ! echo "$ORT_SHA256  target/ort/$ORT.tgz" | shasum -a 256 -c - >/dev/null 2>&1; then
    curl -fsSL --retry 3 -o "target/ort/$ORT.tgz" "https://github.com/microsoft/onnxruntime/releases/download/v1.23.2/$ORT.tgz"
    echo "$ORT_SHA256  target/ort/$ORT.tgz" | shasum -a 256 -c -
  fi
  tar -xzf "target/ort/$ORT.tgz" -C target/ort
esac

OUT=target/mac
APP=$OUT/SCORMCraft.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
# shellcheck disable=SC2086 # a list of files
lipo -create $PROGRAMS -output "$APP/Contents/MacOS/SCORMCraft"
case "$ARCHS" in *x86_64*)
  mkdir -p "$APP/Contents/Frameworks" "$APP/Contents/Resources/licenses"
  cp "target/ort/$ORT/lib/libonnxruntime.1.23.2.dylib" "$APP/Contents/Frameworks/libonnxruntime.dylib"
  cp "target/ort/$ORT/LICENSE" "$APP/Contents/Resources/licenses/onnxruntime.txt"
  cp "target/ort/$ORT/ThirdPartyNotices.txt" "$APP/Contents/Resources/licenses/onnxruntime-notices.txt"
esac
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
  # "Resource busy" now and then on GitHub's Macs: again after ten seconds, up to five times.
  tries=1
  until hdiutil create -volname SCORMCraft -srcfolder "$APP" -ov -format UDZO "$OUT/SCORMCraft.dmg" >/dev/null; do
    [ $tries -lt 5 ] || { echo "error: the disk image couldn't be made" >&2; exit 1; }
    tries=$((tries + 1))
    sleep 10
  done
  echo "built $OUT/SCORMCraft.dmg"
fi

if [ "$INSTALL" = 1 ]; then
  rm -rf "/Applications/SCORMCraft.app"
  ditto "$APP" "/Applications/SCORMCraft.app"
  # Tell Launch Services, so Spotlight and Launchpad list it now.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/SCORMCraft.app"
  echo "installed /Applications/SCORMCraft.app"
fi
