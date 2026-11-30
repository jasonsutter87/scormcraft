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
cargo build --workspace
cargo test --workspace
cargo clippy --workspace

# The player that exported courses ship (needed to export, or to run the app):
(cd apps/player-web && dx build --platform web --profile player)

# The Mac app, to try a change end to end: target/mac/SCORMCraft.app
sh apps/studio/macos/bundle.sh
```

The end-to-end suite in `e2e/` drives the release builds of the server, studio and player with
Playwright; see the scripts there. Run it when you change how the app, the server or an exported
course behaves.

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
- The `flow` check refuses a pull request into `develop` that doesn't come from a `feature/` or `hotfix/`
  branch, one into `staging` that doesn't come from `develop`, and one into `main` that doesn't come from
  `staging`. Rulesets on all three branches require pull requests and a green CI, and block force-pushes
  and deletion.

## What CI checks on a pull request

`.github/workflows/ci.yml` runs on every pull request and every push to `develop`, `staging` and `main`. A change is ready
when all of it is green:

| Job | What it runs |
| --- | ------------ |
| `test` | `cargo build --workspace` and `cargo test --workspace` on Linux |
| `audit` | `Cargo.lock` names only crates.io; no commit in the pull request has an AI co-author line |
| `flow` | pull requests into `develop` come from `feature/` or `hotfix/` branches, into `staging` from `develop`, into `main` from `staging` |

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
