#!/bin/sh
# Run SCORMCraft locally for trying it out. Data persists in ./play-data (gitignored).
# Open http://127.0.0.1:8080. Back up play-data/scormcraft.db before migrating it.
cd "$(dirname "$0")"
mkdir -p play-data/media
# Stripe test keys, if you've put them in play-data/billing.env (gitignored):
#   STRIPE_SECRET_KEY=sk_test_...
#   STRIPE_WEBHOOK_SECRET=whsec_...
# Without it nothing is charged.
if [ -f play-data/billing.env ]; then
  set -a; . play-data/billing.env; set +a
fi
# Plain HTTP on localhost, so the session cookie can't require HTTPS.
SCORMCRAFT_SECURE_COOKIES=0 \
SCORMCRAFT_ADDR=127.0.0.1:8080 \
SCORMCRAFT_DB=play-data/scormcraft.db \
SCORMCRAFT_MEDIA_DIR=play-data/media \
SCORMCRAFT_KOKORO_DIR=models/kokoro \
SCORMCRAFT_PLAYER_DIR=target/dx/scormcraft-player-web/release/web/public \
SCORMCRAFT_STUDIO_DIR=target/dx/scormcraft-studio/release/web/public \
exec target/release/scormcraft-server
