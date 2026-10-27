#!/bin/sh
# Run Podium locally for trying it out. Data persists in ./play-data (gitignored).
# Open http://127.0.0.1:8080. Back up play-data/podium.db before migrating it.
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
PODIUM_SECURE_COOKIES=0 \
PODIUM_ADDR=127.0.0.1:8080 \
PODIUM_DB=play-data/podium.db \
PODIUM_MEDIA_DIR=play-data/media \
PODIUM_KOKORO_DIR=models/kokoro \
PODIUM_PLAYER_DIR=target/dx/podium-player-web/release/web/public \
PODIUM_STUDIO_DIR=target/dx/podium-studio/release/web/public \
exec target/release/podium-server
