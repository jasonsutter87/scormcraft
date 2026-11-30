#!/bin/sh
# Build the Mac DMG on this Mac and add it to a release on scormcraft-releases.
#
#   scripts/release-mac.sh v0.2.0
#
# Windows and Linux are built by .github/workflows/release.yml when the same
# tag is pushed; both land on the same release.
set -e
TAG=${1:?usage: scripts/release-mac.sh v0.2.0}
REPO=jasonsutter87/scormcraft-releases
cd "$(dirname "$0")/.."
sh apps/studio/macos/bundle.sh --dmg
gh release view "$TAG" -R "$REPO" >/dev/null 2>&1 \
  || gh release create "$TAG" -R "$REPO" --title "SCORMCraft ${TAG#v}" --notes "SCORMCraft ${TAG#v} for Mac, Windows and Linux."
# The site's "latest" download link expects this exact name.
cp target/mac/Podium.dmg target/mac/SCORMCraft.dmg
gh release upload "$TAG" -R "$REPO" --clobber target/mac/SCORMCraft.dmg
echo "uploaded target/mac/SCORMCraft.dmg to $REPO $TAG"
