#!/bin/sh
# A throwaway SCORMCraft server for the end-to-end tests: a fresh database and
# media folder in a temp dir, on port 8095 (E2E_PORT picks another). Needs the release builds:
#   cargo build --release -p scormcraft-server --bin scormcraft-server
#   (cd apps/studio && dx build --platform web --profile player)
#   (cd apps/player-web && dx build --platform web --profile player)
# E2E_STUDIO_DIR serves another studio build, e.g. a debug one whose panics
# carry their messages. E2E_SERVER and E2E_PLAYER_DIR point at builds made
# elsewhere (another CARGO_TARGET_DIR).
set -e
cd "$(dirname "$0")/.."
DATA=$(mktemp -d "${TMPDIR:-/tmp}/scormcraft-e2e.XXXXXX")
SCORMCRAFT_SIGNUP=open \
SCORMCRAFT_SECURE_COOKIES=0 \
SCORMCRAFT_PUBLIC_URL=http://127.0.0.1:${E2E_PORT:-8095} \
SCORMCRAFT_ADDR=${E2E_HOST:-127.0.0.1}:${E2E_PORT:-8095} \
SCORMCRAFT_DB="$DATA/scormcraft.db" \
SCORMCRAFT_MEDIA_DIR="$DATA/media" \
SCORMCRAFT_IMPORTS_PER_MINUTE=1000 \
SCORMCRAFT_LTI_PRIVATE=1 \
SCORMCRAFT_KOKORO_DIR=models/kokoro \
SCORMCRAFT_WHISPER_DIR=${E2E_WHISPER_DIR:-models/whisper} \
SCORMCRAFT_PLAYER_DIR=${E2E_PLAYER_DIR:-target/dx/scormcraft-player-web/release/web/public} \
SCORMCRAFT_STUDIO_DIR=${E2E_STUDIO_DIR:-target/dx/scormcraft-studio/release/web/public} \
exec ${E2E_SERVER:-target/release/scormcraft-server}
