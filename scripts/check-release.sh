#!/usr/bin/env bash
# May this tag be released? Run by release.yml before anything is built, with the
# full history checked out. Nothing else stands between a v* tag and every
# installed copy, so whatever can't be told is a no.
#   TAG, SHA (the commit that started the run), REPO (owner/name), ACTOR and TRIGGERED_BY come from the workflow; GH_TOKEN reads the checks.
set -euo pipefail
no() { echo "::error::$1"; exit 1; }

owner=${REPO%%/*}
[ "$ACTOR" = "$owner" ] && [ "$TRIGGERED_BY" = "$owner" ] || no "only $owner releases; this was started by $ACTOR ($TRIGGERED_BY)"

[[ "$TAG" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || no "$TAG isn't a version like v1.2.3"
version=${TAG#v}
commit=$(git rev-parse "HEAD^{commit}")
[ "$commit" = "$(git rev-parse "$SHA^{commit}")" ] && [ "$(git rev-parse "refs/tags/$TAG^{commit}")" = "$commit" ] || no "$TAG has moved since this run started"
git merge-base --is-ancestor "$commit" refs/remotes/origin/main || no "$commit isn't on main"

written=$(awk -F'"' '/^\[workspace.package\]/{on=1} on && /^version *=/{print $2; exit}' Cargo.toml)
[ "$written" = "$version" ] || no "Cargo.toml says $written, not $version"
grep -qE "^## \[${version//./\\.}\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" CHANGELOG.md || no "CHANGELOG.md has no dated section for $version"

# A published release stays as it is: its files are what installed copies check updates against.
draft=$(gh api "repos/$REPO/releases?per_page=100" --jq ".[] | select(.tag_name == \"$TAG\") | .draft")
[ "$draft" != false ] || no "$TAG is already published"

# CI on main, for this very commit. It may still be running right after the merge.
for _ in $(seq 90); do
  read -r status conclusion <<< "$(gh api "repos/$REPO/actions/workflows/ci.yml/runs?branch=main&event=push&head_sha=$commit&per_page=1" \
    --jq '.workflow_runs[0] | "\(.status // "none") \(.conclusion // "none")"')"
  if [ "$status" = completed ]; then
    [ "$conclusion" = success ] || no "CI on main ended with $conclusion for $commit"
    echo "$TAG may be released: $commit is on main and its checks passed"
    exit 0
  fi
  echo "CI on main: $status"
  sleep 30
done
no "CI on main hasn't finished for $commit"
