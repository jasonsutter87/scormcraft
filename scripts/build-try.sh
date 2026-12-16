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

# dx leaves earlier builds' files in its output; start each from empty.
rm -rf "$target/dx/scormcraft-player-web/release/web/public" "$target/dx/scormcraft-studio/release/web/public"
(cd "$root/apps/player-web" && dx build --platform web --profile player --debug-symbols false --locked)
(cd "$root/apps/studio" && dx build --platform web --profile try --debug-symbols false --features try --base-path try --locked)

rm -rf "$out" && mkdir -p "$out/player"
cp -R "$target/dx/scormcraft-studio/release/web/public/." "$out/"
cp "$root/apps/studio/try/sw.js" "$out/sw.js"
# The page's own title and description, for tabs, bookmarks and search.
python3 - "$out/index.html" <<'PY'
import re, sys
p = sys.argv[1]
s = open(p).read()
s = re.sub(r"<title>.*?</title>", "<title>Try SCORMCraft in your browser</title>\n        <meta name=\"description\" content=\"SCORMCraft, the free eLearning authoring tool, running in your browser: no install, no account. Your work stays in this browser.\">", s, count=1, flags=re.S)
# A line to read while the studio downloads (a few MB); it hides once the studio is on the page.
s = s.replace('<div id="main"></div>', '<p class="try-loading" style="font:16px system-ui,sans-serif;color:#555;text-align:center;margin-top:30vh">Loading SCORMCraft…</p>\n        <style>body:has(#main:not(:empty)) .try-loading{display:none}</style>\n        <div id="main"></div>', 1)
# Phones and small touch screens get a note instead of the studio, which needs a
# mouse and a wide window; they skip the download too. "Try anyway" loads it.
m = re.search(r'<script type="module" async src="([^"]+)"></script>', s)
if not m: sys.exit("no studio script tag in index.html")
src = m.group(1)
s = re.sub(r'\s*<link rel="preload" as="script" href="[^"]+" crossorigin>', "", s, count=1)
gate = """<div class="try-small" hidden style="font:16px/1.5 system-ui,sans-serif;color:#222;max-width:26em;margin:18vh auto 0;padding:0 24px;text-align:center">
            <h1 style="font-size:22px;margin:0 0 12px">SCORMCraft needs a bigger screen</h1>
            <p style="margin:0 0 20px">The studio is made for a computer with a mouse or trackpad. Open this page on a computer, or download the free app for Mac, Windows or Linux.</p>
            <p style="margin:0 0 28px"><a href="/download/" style="display:inline-block;background:#1f6b5c;color:#fff;padding:10px 18px;border-radius:8px;text-decoration:none;font-weight:600">Download SCORMCraft</a></p>
            <p style="margin:0;font-size:14px"><a href="/" style="color:#1f6b5c">Back to tryscormcraft.com</a> · <button type="button" class="try-anyway" style="font:inherit;color:#1f6b5c;background:none;border:0;padding:0;text-decoration:underline;cursor:pointer">Try it anyway</button></p>
        </div>
        <script>
            (function () {
                var small = matchMedia("(max-width: 899px), (hover: none) and (pointer: coarse)").matches, anyway = false;
                try { anyway = sessionStorage.getItem("try-anyway") === "1"; } catch (e) {}
                function load() { var s = document.createElement("script"); s.type = "module"; s.src = "SRC"; document.body.appendChild(s); }
                if (!small || anyway) return load();
                document.querySelector(".try-loading").hidden = true;
                var note = document.querySelector(".try-small");
                note.hidden = false;
                note.querySelector(".try-anyway").onclick = function () {
                    try { sessionStorage.setItem("try-anyway", "1"); } catch (e) {}
                    note.hidden = true; document.querySelector(".try-loading").hidden = false; load();
                };
            })();
        </script>""".replace("SRC", src)
s = s.replace(m.group(0), gate, 1)
open(p, "w").write(s)
PY
cp -R "$target/dx/scormcraft-player-web/release/web/public/." "$out/player/"
# The player's files, for the studio to fetch when it exports (dot files left out).
(cd "$out/player" && find . -type f ! -name '.*' ! -name files.json | sed 's|^\./||' | sort | python3 -c 'import json,sys; print(json.dumps([l.strip() for l in sys.stdin if l.strip()]))' > files.json)
[ -f "$out/player/index.html" ] || { echo "no player index.html"; exit 1; }
echo "built $out"
