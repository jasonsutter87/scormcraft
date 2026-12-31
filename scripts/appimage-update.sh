#!/bin/sh
# Pack an AppImage again with what AppImage managers and AppImageUpdate look for: the version and
# where updates are, and beside it a .zsync file, with which only what changed is downloaded.
#
#   scripts/appimage-update.sh out/SCORMCraft-linux-x86_64.AppImage
#
# Run on x86_64 Linux with zsync installed, before the file is signed. The app's own updates don't
# need any of this.
set -eu
FILE=$(realpath "${1:?usage: scripts/appimage-update.sh <file.AppImage>}")
cd "$(dirname "$0")/.."
REPO=https://github.com/jasonsutter87/scormcraft
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
NAME=$(basename "$FILE")
[ -n "$VERSION" ]
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# Pinned: a release of appimagetool, and the part that starts an AppImage.
get() {
  curl -fsSL --retry 3 -o "$WORK/$1" "$2"
  echo "$3  $WORK/$1" | sha256sum -c - >/dev/null
  chmod +x "$WORK/$1"
}
get appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
  ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
get runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
  2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

chmod +x "$FILE"
(cd "$WORK" && "$FILE" --appimage-extract >/dev/null)
APPDIR=$WORK/squashfs-root
DESKTOP=$(find "$APPDIR" -maxdepth 1 -name '*.desktop' | head -1)
[ -n "$DESKTOP" ] || { echo "error: $NAME has no .desktop file" >&2; exit 1; }
# The one at the top is usually a link to the one in usr/share.
DESKTOP=$(realpath "$DESKTOP")
case "$DESKTOP" in "$APPDIR"/*) ;; *) echo "error: the .desktop file is outside $NAME" >&2; exit 1 ;; esac

# In the main group, before any group that follows it.
awk -v repo="$REPO" -v version="$VERSION" '
  function add() {
    print "X-AppImage-Name=SCORMCraft"; print "X-AppImage-Version=" version; print "X-AppImage-Arch=x86_64"
    print "X-AppImage-Homepage=" repo; print "X-AppImage-UpdateURL=" repo; done = 1
  }
  /^X-AppImage-/ { next }
  /^\[/ && main && !done { add() }
  /^\[Desktop Entry\]/ { main = 1 }
  { print }
  END { if (!done) add() }
' "$DESKTOP" > "$WORK/desktop"
cat "$WORK/desktop" > "$DESKTOP"

"$PWD/scripts/appimage-parts.sh" "$APPDIR"

# It writes the .zsync file into the folder it runs in.
cd "$(dirname "$FILE")"
rm -f "$FILE" "$NAME.zsync"
ARCH=x86_64 VERSION=$VERSION APPIMAGE_EXTRACT_AND_RUN=1 "$WORK/appimagetool" --no-appstream --runtime-file "$WORK/runtime" \
  --updateinformation "gh-releases-zsync|jasonsutter87|scormcraft|latest|$NAME.zsync" "$APPDIR" "$NAME"

# What was asked for is in it, and it still starts as an AppImage.
[ "$("./$NAME" --appimage-updateinformation)" = "gh-releases-zsync|jasonsutter87|scormcraft|latest|$NAME.zsync" ]
[ -s "$NAME.zsync" ]
grep -a -m1 "^Filename: $NAME\$" "$NAME.zsync"
(cd "$WORK" && rm -rf squashfs-root && "$FILE" --appimage-extract '*.desktop' >/dev/null)
grep -h "^X-AppImage-Version=$VERSION\$" "$WORK"/squashfs-root/*.desktop
ls -la "$NAME" "$NAME.zsync"
