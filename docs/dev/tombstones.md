# Tombstones: finding code nothing reaches

Code that nothing calls piles up as features come and go. A tombstone pass looks for it before a release. Nothing
here deletes anything by itself: the output is a list, and a person (or the compiler) decides.

## The method: coverage, not marks

Rust has precise coverage tooling, so there are no source marks to add. Run every test suite with coverage on and
list the functions that were never executed.

```sh
cargo install cargo-llvm-cov --locked          # once; needs `rustup component add llvm-tools`
export CARGO_TARGET_DIR=/some/scratch/target   # the instrumented build is large (4 GB or more)

# scratch HOME and data, never real user data
export SCORMCRAFT_DATA_DIR=$SCRATCH/data SCORMCRAFT_DB=$SCRATCH/data/t.db
HOME=$SCRATCH/home cargo llvm-cov --no-report --workspace --locked
# the studio's desktop-only code:
HOME=$SCRATCH/home cargo llvm-cov --no-report -p scormcraft-studio --no-default-features --features desktop --locked
cargo llvm-cov report --json --output-path cov.json
```

In `cov.json`, `data[0].functions[]` has a `count` and `regions` (the first region's first number is the start line)
for every function, closure and generic instance. A source function is unexecuted only if **all** its instances
have `count == 0`; group by file and start line. The report is only valid against the checkout it was built from, so
read source lines from that commit.

## Triage

Every zero-hit function goes into one of three bins:

1. **Dead.** Nothing calls it: `git grep -w <name>` finds only the definition (and tests), and it is not reached
   through a macro, a string, a trait or serde. Remove it; the compiler is the final judge.
2. **Reachable but untested.** UI handlers and dialogs, platform-only code (`cfg(windows)` and so on), migrations,
   error paths, the updater's install paths, and wasm/player code that only the e2e suite drives.
3. **Unsure.** Leave it and write it down.

Only bin 1 is removed, in small commits, with no behaviour change. Keep security fixes and their guards untouched.

## What coverage cannot see

The Dioxus UI (`apps/studio`, `crates/player-ui`, the component code in `crates/render`) is mostly exercised by the
Playwright suite in `e2e/`, which runs release builds and is not instrumented, so most of it shows up as zero hits.
Treat the UI as bin 2 unless the e2e suite is run with coverage as well. Closures and generic instances inflate the
raw count; compare by source function, not by symbol.

## Where the findings go

Keep the list of bin 2 and 3 items out of the repository: write it to `.tombstones/report.md` (git-ignored) or put
it in the pull request description.
