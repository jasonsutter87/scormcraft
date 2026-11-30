#!/bin/sh
# Build the Mac DMG and the Mac update file on this Mac and add them to this repo's release for the tag.
#
#   scripts/release-mac.sh v0.2.0
#
# Windows and Linux are built by .github/workflows/release.yml when the same
# tag is pushed; all land on the same release.
#
# The update file (SCORMCraft.app.tar.gz) is signed here with YOUR update-signing key
# (~/.scormcraft-keys/update-signing-key.pem, made by scripts/new-update-key.sh); openssl asks
# for its passphrase in this Terminal. Set UPDATE_SIGNING_KEY_FILE to use another key file.
# The key and passphrase are never read by this script, only by openssl.
set -e
TAG=${1:?usage: scripts/release-mac.sh v0.2.0}
REPO=jasonsutter87/scormcraft
cd "$(dirname "$0")/.."
export UPDATE_SIGNING_KEY_FILE=${UPDATE_SIGNING_KEY_FILE:-$HOME/.scormcraft-keys/update-signing-key.pem}

# Check the signing setup before the long build: an unsigned release can't be used by anyone's updater.
KEY_ID=$(awk '$1=="signing"{print $2}' crates/updater/update-keys.txt)
if [ -z "$KEY_ID" ] || [ "$KEY_ID" = placeholder ]; then
  echo "error: crates/updater/update-keys.txt still has the placeholder public key. Run scripts/new-update-key.sh first." >&2
  exit 1
fi
if [ ! -f "$UPDATE_SIGNING_KEY_FILE" ]; then
  echo "error: the signing key $UPDATE_SIGNING_KEY_FILE isn't here. Run scripts/new-update-key.sh, or set UPDATE_SIGNING_KEY_FILE." >&2
  exit 1
fi

sh apps/studio/macos/bundle.sh --dmg

# The update file: the app, packed so it unpacks as SCORMCraft.app. The arm64 build keeps the plain name.
case "$(uname -m)" in
  arm64) PLATFORM=darwin-aarch64; NAME=SCORMCraft.app.tar.gz ;;
  *) PLATFORM=darwin-x86_64; NAME=SCORMCraft-x86_64.app.tar.gz ;;
esac
OUT=target/mac
rm -f "$OUT/$NAME" "$OUT/$NAME.sig" "$OUT"/platform-darwin-*.json
COPYFILE_DISABLE=1 tar -czf "$OUT/$NAME" -C "$OUT" SCORMCraft.app
(
  cd "$OUT"
  python3 ../../scripts/update-manifest.py sign "$NAME"
  python3 ../../scripts/update-manifest.py fragment --platform "$PLATFORM" --url "https://github.com/$REPO/releases/download/$TAG/$NAME" "$NAME"
)

gh release view "$TAG" -R "$REPO" >/dev/null 2>&1 \
  || gh release create "$TAG" -R "$REPO" --title "SCORMCraft ${TAG#v}" --notes "SCORMCraft ${TAG#v} for Mac, Windows and Linux."
gh release upload "$TAG" -R "$REPO" --clobber "$OUT/SCORMCraft.dmg" "$OUT/$NAME" "$OUT/$NAME.sig" "$OUT/platform-$PLATFORM.json"
echo "uploaded the DMG and the update file to $REPO $TAG"

# If the Windows and Linux build has already published latest.json, add the Mac to it (and sign it again);
# otherwise that build adds the Mac files when it publishes.
if gh release view "$TAG" -R "$REPO" --json assets -q '.assets[].name' | grep -qx latest.json; then
  WORK=$(mktemp -d)
  trap 'rm -rf "$WORK"' EXIT
  gh release download "$TAG" -R "$REPO" -p 'platform-*.json' -D "$WORK"
  (cd "$WORK" && python3 "$OLDPWD/scripts/update-manifest.py" manifest --tag "$TAG" --key-id "$KEY_ID" --out latest.json platform-*.json)
  gh release upload "$TAG" -R "$REPO" --clobber "$WORK/latest.json" "$WORK/latest.json.sig"
  echo "updated latest.json with the Mac file"
else
  echo "latest.json isn't on the release yet: the Windows and Linux build will include the Mac file when it publishes."
fi
