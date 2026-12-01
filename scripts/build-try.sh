#!/usr/bin/env bash
# Build the in-browser studio for tryscormcraft.com/try: the studio with no
# server (`--features try`), its service worker, and the web player that
# exports ship, all in one folder to publish at /try/.
#
#   scripts/build-try.sh [out-dir]      (default: target/try-site/try)
#
# The `player` profile is release without stripping: stripping removes the
# section wasm-bindgen needs (see the workspace Cargo.toml).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-$root/target/try-site/try}"
target="${CARGO_TARGET_DIR:-$root/target}"

(cd "$root/apps/player-web" && dx build --platform web --profile player)
(cd "$root/apps/studio" && dx build --platform web --profile player --features try --base-path try)

rm -rf "$out" && mkdir -p "$out/player"
cp -R "$target/dx/scormcraft-studio/release/web/public/." "$out/"
cp "$root/apps/studio/try/sw.js" "$out/sw.js"
# The page's own title and description, for tabs, bookmarks and search.
python3 - "$out/index.html" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
s = re.sub(r"<title>.*?</title>", "<title>Try SCORMCraft in your browser</title>\n        <meta name=\"description\" content=\"SCORMCraft, the free eLearning authoring tool, running in your browser: no install, no account. Your work stays in this browser.\">", s, count=1, flags=re.S)
open(p, "w").write(s)
PY
cp -R "$target/dx/scormcraft-player-web/release/web/public/." "$out/player/"
# The player's files, for the studio to fetch when it exports (dot files left out).
(cd "$out/player" && find . -type f ! -name '.*' ! -name files.json | sed 's|^\./||' | sort | python3 -c 'import json,sys; print(json.dumps([l.strip() for l in sys.stdin if l.strip()]))' > files.json)
[ -f "$out/player/index.html" ] || { echo "no player index.html"; exit 1; }
echo "built $out"
