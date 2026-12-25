# Contributing to SCORMCraft

Thanks for helping. SCORMCraft is free and open source under the [MIT license](LICENSE), and
you don't need to write code to make it better: reporting a bug, fixing a help page, sharing a
course or a theme pack, or telling us what a Storyline import got wrong all count. The
[contribute page](https://tryscormcraft.com/contribute/) lists the ways in. This file is for
changes to the code.

## The rule: a change lands with its tests

A fix comes with a test that fails without it. A feature comes with tests for what it does and
for the inputs that should be refused. Keep the build and the full test suite green.

## Building and running the tests

You need a recent stable Rust toolchain. The desktop app and the web player use the
[Dioxus CLI](https://dioxuslabs.com) (`dx`, version 0.7.10) and the `wasm32-unknown-unknown`
target. On Linux, the desktop web view also needs a few system packages (the list is in
`.github/workflows/ci.yml`).

```sh
cargo build --locked --workspace
cargo test --locked --workspace
cargo clippy --locked --workspace

# The player that exported courses ship (needed to export, or to run the app):
(cd apps/player-web && dx build --platform web --profile player --debug-symbols false --locked)

# The Mac app, to try a change end to end: target/mac/SCORMCraft.app
sh apps/studio/macos/bundle.sh
```

The end-to-end suite in `e2e/` drives the release builds of the server, studio and player with
Playwright; see the scripts there. Run it when you change how the app, the server or an exported
course behaves.

The studio with no server (tryscormcraft.com/try) has a suite of its own, run in Chromium, Firefox
and WebKit: `scripts/build-try.sh`, then `npm run test:try` in `e2e/`. Set `E2E_STORY` to a `.story`
file to try a Storyline import too; without one that test is skipped.

## How changes flow

```
feature/<name> ─┐
                ├─PR─>  develop  ─PR─>  staging  ─PR─>  main  ─tag v*─>  release
hotfix/<name>  ─┘
```

- **Open your pull request against `develop`** (the default branch), from a short-lived branch named
  `feature/<name>` (for example `feature/hotspot-quiz`) or `hotfix/<name>` (for example
  `hotfix/scorm-resume`). It's squash-merged when CI is green, and the branch is deleted.
- **`staging`** is the release candidate: `develop` is merged into it when a release is close.
- **`main`** holds released code only. It takes pull requests from `staging`, and releases are tagged
  from it (`v0.1.0`, …), which builds the Mac, Windows and Linux packages onto GitHub Releases.
- A release starts with a freeze pull request from `release/<x.y.z>` into `develop` that sets the version
  and turns the CHANGELOG's Unreleased section into that version.
- **An urgent fix to a released version** can skip the queue: branch `release/<x.y.z>` from the last release's tag, add
  only the fix, the version and its CHANGELOG section, and open the pull request against `main`. The fix goes into
  `develop` too. It doesn't pass through `staging`, so keep it to a small fix that can't wait.
- The `flow` check refuses a pull request into `develop` that doesn't come from a `feature/`, `hotfix/` or
  `release/` branch, one into `staging` that doesn't come from `develop`, and one into `main` that doesn't come from
  `staging` or a `release/<x.y.z>` branch. Rulesets on all three branches require pull requests and a green CI, and block force-pushes
  and deletion.

## Signing updates

The desktop app updates itself (README, "Updates"), and installs only what is signed with an Ed25519 key it carries.
The public keys are in `crates/updater/update-keys.txt`; the private key lives encrypted on the maintainer's machine
(`~/.scormcraft-keys/`) and in two secrets of the protected GitHub environment `release`, `UPDATE_SIGNING_KEY` (the
encrypted PEM) and `UPDATE_SIGNING_KEY_PASSPHRASE`. Agents and contributors never handle either.

**The `release` environment:** the signing and publishing job of `release.yml` runs in the `release` environment, which
only accepts `v*` tags, so no other workflow, branch or pull request can read the key. A tag ruleset lets only repository
admins create, move or delete `v*` tags, and `scripts/check-release.sh` stops the run before anything is built unless the
repository's owner started it and the tagged commit is on `main`, passed its checks there, and carries the tag's version in
`Cargo.toml` and the CHANGELOG. Nobody is asked to approve after that: pushing the tag is the release. Every action in
every workflow is pinned to a full commit SHA, `cargo` and `dx` run with `--locked`, and `dioxus-cli` is installed at an
exact version (`DX_VERSION` in `release.yml`) from its crates.io release; the `pinned-actions` CI job fails if any of that
slips. To update a pin on purpose: `gh api repos/<owner>/<action>/commits/<tag> --jq .sha`, then put the version in the
trailing comment.

**Moving the secrets into the environment (maintainer, once, in your own Terminal):** if the two secrets are still
repository-level, copy them into the environment and then delete the repository-level ones:

```sh
gh secret set UPDATE_SIGNING_KEY --env release -R jasonsutter87/scormcraft < ~/.scormcraft-keys/update-signing-key.pem
gh secret set UPDATE_SIGNING_KEY_PASSPHRASE --env release -R jasonsutter87/scormcraft      # it asks you to type the passphrase
gh secret delete UPDATE_SIGNING_KEY -R jasonsutter87/scormcraft
gh secret delete UPDATE_SIGNING_KEY_PASSPHRASE -R jasonsutter87/scormcraft
```

The workflow refers to the secrets by the same names, so nothing else changes.

**First time (maintainer, in your own Terminal):** `scripts/new-update-key.sh` makes the key (openssl asks for the
passphrase), writes the public half to `update-keys.txt` and prints the two `gh secret set` commands to run. Commit
the `update-keys.txt` change. Until then the file holds a placeholder key: the app refuses to install any update, and
the release workflow and `scripts/release-mac.sh` refuse to publish. Back the key and passphrase up in a password
manager: if they are lost, no update can be signed again and everyone must reinstall by hand.

**What a release does:** a `v*` tag on main runs `release.yml`. It builds the Windows `.msi`, setup `.exe`
(for one person) and portable `.zip`, the Linux `.deb`, `.rpm` and AppImage, and the Mac (Apple silicon) DMG and `SCORMCraft.app.tar.gz`. The publish job, in the protected `release`
environment, signs the `.msi`, the setup `.exe`, the AppImage and the Mac update file
(`openssl pkeyutl -sign -rawin`, giving `<file>.sig`, base64), joins them into `latest.json` (`version`, `notes` from
this CHANGELOG, `pub_date`, `key_id`, and per platform `url`, `signature`, `size`, `sha256`), signs that too
(`latest.json.sig`), and uploads everything to a draft of the tag's release, which it publishes once every file is there. Nothing has to be
built by hand. To write the notes yourself, make the draft before pushing the tag; otherwise they are the CHANGELOG's.
`scripts/release-mac.sh` still builds and signs the Mac files on a Mac with the key file, if CI ever can't (or for an
Intel build); whichever of the two runs second completes `latest.json`. The app reads `latest.json` from the latest GitHub release, so publishing the
release (taking it out of draft) is what makes an update available. `scripts/update-manifest.py` does the signing and
manifest building.

**Rotating the key** (a new key `v2`, without stranding installed copies):

1. `scripts/new-update-key.sh v2` makes the key and adds `key v2 ...` to `update-keys.txt`. The `signing` line still
   says `v1`. Do not touch the secrets yet.
2. Ship a release (signed with `v1` as usual). Apps that update to it now accept both `v1` and `v2`.
3. Once enough installs have updated, set the secrets to the `v2` key (the two `gh secret set` commands the script
   printed), change the line to `signing v2`, and ship the next release. It is signed with `v2`, and its manifest says
   `"key_id": "v2"`.
4. Much later, remove `key v1` from the file. Apps still carrying only `v1` can't update any more and must be reinstalled.

If the private key leaks, do the same, but the leaked key's installs are exposed until they update: ship the `v2` release
at once and tell people to install it by hand.

Tests for all of this run with `cargo test -p scormcraft-updater` (a throwaway key made in memory, and another made with
`openssl` the way the release makes one).

## What CI checks on a pull request

`.github/workflows/ci.yml` runs on every pull request and every push to `develop`, `staging` and `main`. A change is ready
when all of it is green:

| Job | What it runs |
| --- | ------------ |
| `test` | `cargo build --locked --workspace` and `cargo test --locked --workspace` on Linux |
| `audit` | `Cargo.lock` names only crates.io; no commit in the pull request has an AI co-author line |
| `flow` | pull requests into `develop` come from `feature/`, `hotfix/` or `release/` branches, into `staging` from `develop`, into `main` from `staging` or a `release/<x.y.z>` branch |

`.github/workflows/lms.yml` plays exports in a real Moodle and connects the server to it with LTI. It runs only when a
pull request changes the version, as every release does, or what an LMS sees.

CI has read-only access to the repository and no secrets.

## Pull requests

- Small, logical commits; say what changed and why.
- Run what you touched before you push (the commands above).
- Don't commit databases (`*.db`), `.env` files, builds from `target/` or anything from your home folder.
- **No AI co-author lines.** You're welcome to use AI tools, but the commit is yours: leave out
  `Co-authored-by: Claude …` (and any other assistant) and "Generated with …" footers. Help › About and GitHub's
  contributor list are for people. CI fails a pull request whose commits name Claude or Anthropic as a co-author;
  `git commit --amend` (or `git rebase -i`) removes the line, and Claude Code's attribution setting stops it
  being added.
- Security problems: see [SECURITY.md](SECURITY.md), not a public issue.

## License

By contributing you agree your work is released under the [MIT license](LICENSE).
