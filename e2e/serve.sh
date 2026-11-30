#!/bin/sh
# A throwaway SCORMCraft server for the end-to-end tests: a fresh database and
# media folder in a temp dir, on port 8095. Needs the release builds:
#   cargo build --release -p scormcraft-server --bin scormcraft-server
#   (cd apps/studio && dx build --platform web --profile player)
#   (cd apps/player-web && dx build --platform web --profile player)
# E2E_STUDIO_DIR serves another studio build, e.g. a debug one whose panics
# carry their messages.
set -e
cd "$(dirname "$0")/.."
DATA=$(mktemp -d -t scormcraft-e2e)
SCORMCRAFT_SECURE_COOKIES=0 \
SCORMCRAFT_ADDR=127.0.0.1:8095 \
SCORMCRAFT_DB="$DATA/scormcraft.db" \
SCORMCRAFT_MEDIA_DIR="$DATA/media" \
SCORMCRAFT_IMPORTS_PER_MINUTE=1000 \
SCORMCRAFT_KOKORO_DIR=models/kokoro \
SCORMCRAFT_PLAYER_DIR=target/dx/scormcraft-player-web/release/web/public \
SCORMCRAFT_STUDIO_DIR=${E2E_STUDIO_DIR:-target/dx/scormcraft-studio/release/web/public} \
exec target/release/scormcraft-server
