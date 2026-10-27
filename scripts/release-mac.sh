#!/bin/sh
# Build the Mac DMG on this Mac and add it to a release on podium-releases.
#
#   scripts/release-mac.sh v0.2.0
#
# Windows and Linux are built by .github/workflows/release.yml when the same
# tag is pushed; both land on the same release.
set -e
TAG=${1:?usage: scripts/release-mac.sh v0.2.0}
REPO=jasonsutter87/podium-releases
cd "$(dirname "$0")/.."
sh apps/studio/macos/bundle.sh --dmg
gh release view "$TAG" -R "$REPO" >/dev/null 2>&1 \
  || gh release create "$TAG" -R "$REPO" --title "Podium ${TAG#v}" --notes "Podium ${TAG#v} for Mac, Windows and Linux."
gh release upload "$TAG" -R "$REPO" --clobber target/mac/Podium.dmg
echo "uploaded target/mac/Podium.dmg to $REPO $TAG"
