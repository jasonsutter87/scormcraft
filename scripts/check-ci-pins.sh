#!/usr/bin/env bash
# Guards the supply chain: every action in .github (workflows and local
# actions, in any YAML form: block, flow `{uses: ...}`, quoted keys or values)
# is pinned to a full commit SHA, and cargo always runs with --locked
# (including `cargo +toolchain build`, and commands continued over lines;
# a --locked that only appears in a trailing comment does not count).
# Run from the repository root. Exit 1 when something is not pinned.
set -u
fail=0

files=$(find .github -type f \( -name '*.yml' -o -name '*.yaml' \) 2>/dev/null)

# 1. Actions. Look at every `uses` key, wherever it sits on the line.
for f in $files; do
  awk -v f="$f" '
    /^[[:space:]]*#/ { next }
    {
      line = $0
      while (match(line, /["'\'']?uses["'\'']?[[:space:]]*:[[:space:]]*[^,}]*/)) {
        item = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        val = item
        sub(/^["'\'']?uses["'\'']?[[:space:]]*:[[:space:]]*/, "", val)
        sub(/[[:space:]]+#.*$/, "", val)
        gsub(/["'\'']/, "", val)
        sub(/[[:space:]]+$/, "", val)
        if (val ~ /^\.\//) next
        if (val !~ /@[0-9a-f]{40}$/) { printf "%s:%d: %s\n", f, NR, item; bad = 1 }
      }
    }
    END { exit bad }
  ' "$f" || fail=1
done
[ "$fail" = 1 ] && echo "::error::Pin every action above to a full 40-character commit SHA (version in a trailing comment)."

# 2. cargo. Join continued lines, drop comments, then require --locked.
cargo_bad=0
targets="$files"
for t in scripts apps/studio/macos/bundle.sh; do
  [ -e "$t" ] && targets="$targets $(find "$t" -type f ! -name check-ci-pins.sh)"
done
for f in $targets; do
  out=$(awk -v f="$f" '
    { raw = $0
      if (cur == "") start = NR
      if (raw ~ /\\[[:space:]]*$/) { sub(/\\[[:space:]]*$/, "", raw); cur = cur raw " "; next }
      cur = cur raw
      check(cur, start); cur = "" }
    function check(s, n) {
      if (s ~ /^[[:space:]]*#/) return
      sub(/[[:space:]]#.*$/, "", s)
      if (s ~ /cargo[[:space:]]+(\+[^[:space:]]+[[:space:]]+)?(build|test|run|install|bundle|check|clippy|binstall|doc|bench|fetch)([[:space:]]|$)/ && s !~ /--locked/)
        printf "%s:%d: %s\n", f, n, s
    }
  ' "$f")
  if [ -n "$out" ]; then echo "$out"; cargo_bad=1; fi
done
if [ "$cargo_bad" = 1 ]; then
  echo "::error::Run cargo with --locked in the lines above."
  fail=1
fi
# 3. The Linux AppImage starts WebKit's helpers from the folder the studio starts in (see
# scripts/appimage-parts.sh). If the studio ever moved to another folder, such as a course's, a file
# put there could be run. So nothing in the app may change its working folder.
if grep -rn --include='*.rs' -E 'set_current_dir|chdir\(' apps crates 2>/dev/null; then
  echo "::error::The app must not change its working folder (the AppImage's WebKit helpers depend on it)."
  fail=1
fi
exit "$fail"
