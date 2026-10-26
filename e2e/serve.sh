#!/bin/sh
# A throwaway Podium server for the end-to-end tests: a fresh database and
# media folder in a temp dir, on port 8095. Needs the release builds:
#   cargo build --release -p podium-server --bin podium-server
#   (cd apps/studio && dx build --platform web --profile player)
#   (cd apps/player-web && dx build --platform web --profile player)
# E2E_STUDIO_DIR serves another studio build, e.g. a debug one whose panics
# carry their messages.
set -e
cd "$(dirname "$0")/.."
DATA=$(mktemp -d -t podium-e2e)
PODIUM_SECURE_COOKIES=0 \
PODIUM_ADDR=127.0.0.1:8095 \
PODIUM_DB="$DATA/podium.db" \
PODIUM_MEDIA_DIR="$DATA/media" \
PODIUM_IMPORTS_PER_MINUTE=1000 \
PODIUM_KOKORO_DIR=models/kokoro \
PODIUM_PLAYER_DIR=target/dx/podium-player-web/release/web/public \
PODIUM_STUDIO_DIR=${E2E_STUDIO_DIR:-target/dx/podium-studio/release/web/public} \
exec target/release/podium-server
