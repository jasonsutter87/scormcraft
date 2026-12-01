#!/usr/bin/env bash
# Build the in-browser studio for tryscormcraft.com/try: the studio with no
# server (`--features try`), its files fetched from /try/.
#
#   scripts/build-try.sh            -> target/dx/scormcraft-studio/release/web/public
#
# The `player` profile is release without stripping: stripping removes the
# section wasm-bindgen needs (see the workspace Cargo.toml).
set -euo pipefail
cd "$(dirname "$0")/../apps/studio"
dx build --platform web --profile player --features try --base-path try "$@"
