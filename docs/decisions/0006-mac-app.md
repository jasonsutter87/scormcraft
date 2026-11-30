# 0006: The studio as a Mac app

Status: accepted. Recorded 2026-10-26.

## Context

SCORMCraft is written in Rust throughout, and its studio is a Dioxus app, which
can build for the desktop as well as the browser. But the studio only ever
ran in a browser, and wherever it needed the page (timers, element sizes,
focus, media, downloads, pop-out windows) it called the browser's APIs
directly through `web-sys`, about a hundred places in the studio, the player
and the renderer. A desktop build compiles those calls but they fail when
run. Dioxus desktop draws in the system web view (WebKit on macOS), so the
interface looks the same; what differs is everything around it.

## Decision

1. **One app, two builds.** `scormcraft-studio` builds for the browser by
   default and as the Mac app with `--no-default-features --features desktop`.
   The browser build is unchanged in behaviour.
2. **The server runs inside the app.** The desktop build links `scormcraft-server`
   and runs its router on its own runtime. Requests go to it in-process,
   never over a network: there is no port for anything else to reach. Data
   lives in `~/Library/Application Support/SCORMCraft` (database, media and the
   session token, readable by the user only, so a restart keeps you signed
   in). The window's requests for server files (`/api/...`: pictures, media,
   fonts) reach it through an asset handler; requests from sandboxed content
   (an embed, origin `null`) are refused.
3. **A platform split, by target.** Browser code stays as it was, behind
   `cfg(target_arch = "wasm32")`; each module that touches the page has a
   native twin, named `native.rs` (`page`, `editor/a11y`, the voiceover's
   `audio`, `player-ui`, `render`), plus `scormcraft-platform` for timers, clocks
   and randomness. The studio's HTTP goes through `crate::http`.
4. **The page, from Rust.** Native code reaches the window through script
   (`scormcraft_platform::eval` / `run`) and the helpers the app installs in each
   window (`apps/studio/src/desktop/dom.js`, `window.scormcraft`). The web
   server's content security policy forbids evaluated script, so browser code
   still must not use it; a test enforces that outside the native files.
5. **Native where it is better.** Pop-out panes are native windows sharing the
   editor's state; exports use the macOS Save dialog; voiceover recordings are
   decoded in Rust (symphonia) rather than in the web view; links open in the
   user's browser.
6. **Tested like the web build.** Development builds have a script bridge
   (`SCORMCRAFT_DRIVE_DIR`): `e2e/desktop` launches the app with fresh data, runs
   scripts in its window, screenshots only its own window, and checks
   sign-in across restarts, import, editing, presenting, pop-outs and export.
   Release builds leave the bridge out.

## Consequences

- Each new use of the page needs a browser and a native version; putting it in
  one of the split modules keeps that in one place.
- Reads of the page are asynchronous in the app (the answer comes back from
  the window), so helpers that read it are `async` on both builds.
- Sharing the app beyond this Mac needs a Developer ID signature and
  notarization; reviewers' links still need a hosted server
  (`SCORMCRAFT_PUBLIC_URL`), since the app's server isn't reachable from outside.
