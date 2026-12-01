# Changelog

What changed in each SCORMCraft release, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- Self-hosted servers: sign-up is now closed by default. The first account becomes the owner; after that, people join by invitation. Set `SCORMCRAFT_SIGNUP=open` to let anyone create an account. The studio hides "Create an account" on a closed server and explains how to join; an invited address can still make its account from the invitation's page. The desktop app is unaffected.
- Self-hosted servers: a 10 GB storage quota per organisation (media, imports and saved revisions; `SCORMCRAFT_STORAGE_QUOTA_GB`), an upload rate limit per user, built-in header and body timeouts, and a connection cap (`SCORMCRAFT_HEADER_TIMEOUT_SECS`, `SCORMCRAFT_BODY_TIMEOUT_SECS`, `SCORMCRAFT_MAX_CONNECTIONS`). Review links are throttled too, and the database is no longer locked while a large course is read. See "Running a public server" in docs/development.md (4 GB RAM minimum; a reverse proxy is recommended).
- Revision history is now kept as the newest 100 saves of each course, plus the last save of each day for 90 days, plus any revision that is named or that a review points at; older ones are pruned (server and desktop app). `SCORMCRAFT_REVISIONS_KEEP` and `SCORMCRAFT_REVISIONS_DAILY_DAYS` change it; `0` keeps every revision. This replaces keeping every saved document forever.
- Hardening for 0.1.0: imports (Storyline, PowerPoint, SCORM, theme packs, JSON) bound how deeply files nest and how much they expand, and refuse oversized ones with a clear message; conversion runs off the main server threads; exporting and reviewing a course scan its media in linear time; a chain of triggers that keeps feeding itself is stopped after 1,000 actions (the player and slide show say so, and File > Info lists the slides affected); undo keeps a bounded number of steps.
- Dependency updates: lettre, ammonia, url, cookie and related crates.

### Fixed

- Review comments and reviewer names sent through a hosted review link have control and direction-changing characters removed, the same as comments imported from a review file. A review file with impossible dates, or comments from more than 50 different reviewers for one course, is refused with a clear message.
- Hardening for 0.1.0: a slow or non-reading client can no longer hold server connections (write timeout `SCORMCRAFT_WRITE_TIMEOUT_SECS`, minimum request rate `SCORMCRAFT_MIN_BODY_RATE`, and a per-address connection cap `SCORMCRAFT_MAX_CONNECTIONS_PER_IP`, off behind a trusted proxy); the storage quota holds under simultaneous uploads; only live review links keep old revisions from being pruned; more invisible and direction-changing characters are removed from comments; invitation emails match on ASCII case only; XML with entity declarations is refused on import; the CI check for pinned actions and `--locked` covers more YAML forms.
- The server forgets expired sign-in sessions, and its rate limiter no longer slows down when many different clients have been seen.

- Classic ribbon: the Design tab's theme gallery no longer spills out of the ribbon with a scrollbar over the captions. Galleries (themes, colourways, transitions) now show a fixed window of tiles with scroll arrows and a "more" button that opens everything in a panel, with Apply inside it; when the window is too narrow, groups fold into one button (icon and name) that opens them, like Office. Captions always show, and ribbon text can no longer be selected by dragging.
- The Desktop and Phone toggle is back in the status bar in the Classic layout (the icons in the view tabs and the View tab's buttons stay).
- The slide inspector's Background (and Fill, Border colour) showed `var(--pd-text)` for a theme colour; it now says "Theme text" and shows the colour it stands for. Course files are unchanged.
- With a block selected in the Classic layout, the slide could sit too far left, cutting off its edge; the slide now stays centred and fully visible at Fit.
- The Animations pane said "Missing object" for animations on blocks inside rows, columns and groups (such as the example courses). They are named now, and motion paths on those blocks show and edit too.
- A copy of SCORMCraft without its course player now says so plainly ("This copy of SCORMCraft is missing its course player, so it can't export. Download SCORMCraft again from tryscormcraft.com.") instead of naming a setting. Mac, Windows and Linux builds are refused if the player didn't build.
- Hardening for 0.1.0 (desktop app): the updater is stricter about the version and address it accepts, only tidies up files it made itself, and no longer holds a whole download in memory twice; the app's data folder is readable by you only (folder `0700`, files `0600`, also for existing installs; a folder you choose with `SCORMCRAFT_DATA_DIR` that someone else owns is left alone); the thank-you list in About drops hidden and direction-changing characters from names. Releases are built with locked dependencies and pinned actions.

## [0.1.0] - 2026-12-01

The first public release of SCORMCraft, the free, open-source eLearning authoring tool that grew out of the project
formerly called Podium. Build interactive courses on a design-tool canvas, bring in your Storyline, PowerPoint and SCORM
content, and publish to any LMS. Courses are stored in an open format, so they stay yours.

### Added

- Help > About SCORMCraft: the version, the website, GitHub, license and what's new, and a "Thank you" list of everyone who has contributed. The list is read from the project's git history when the app is built (authors only, bots left out, each person once, names and GitHub logins only). Open it from the Classic ribbon's Help tab or the More menu.
- **App skins.** Appearance (in the library's more (…) menu, the editor's More menu and File > Settings) changes how SCORMCraft itself looks, with live previews: Classic (the default: light grey chrome, a white ribbon and a blue accent, laid out like an Office app: a title bar with quick access (save, undo, redo), a blue File button that opens the File page, tabs for Home, Insert, Slides, Design, Transitions, Animations, View and Help, a Format tab that appears when something is selected, a slide rail on the left, notes and timeline under the slide, and a docked side panel with Triggers and Properties in sections that fold; narrow windows shrink the ribbon to icons), Workshop (the SCORMCraft look), Night Gum (dark), Studio and High Contrast (black and white, AAA, heavy focus ring). Choose the layout (ribbon or floating toolbar), edit colours, corner radius and font, undo your changes, save your own skin, and import or export `.scormskin` files (kept in Documents/SCORMCraft/Skins on the desktop app). Skin files are checked value by value: only plain colours, pixel sizes and font names are accepted, so a skin can't load or run anything. Slide content and course themes are not affected.
- A welcome screen for an empty library, with the koala and three ways to start: New course, the bundled Workplace Safety example, or Import course. Courses are cards (title, slide count, "Edited 2 days ago") with a menu to rename or delete; deleting asks in a dialog and is permanent. With two or more courses there is search and sort. Import theme moved into a header menu.
- **Automatic updates (desktop).** SCORMCraft checks for a new version shortly after it starts and once a day while it's open,
  downloads it in the background and offers "SCORMCraft X.Y.Z is ready - Restart to update", with what's new and Later. Every
  update is signed (Ed25519) and checked against a key built into the app before anything is installed; anything that
  doesn't verify is refused. The only requests are for the release's `latest.json` and the update file, both from this
  project's GitHub releases; nothing about you is sent. Turn it off with Updates > "Check for updates automatically", or
  check by hand with "Check for updates...". The Mac app, the Windows installer and the Linux AppImage update themselves;
  a `.deb` install tells you a new version is available and points to the download.
- **No sign-in on the desktop app.** SCORMCraft opens straight to your courses: no account, password or organisation to set
  up. Existing courses are kept; accounts, teams and invitations stay in the self-hosted server.
- **Review without accounts (desktop).** "Share for review…" saves a copy of your course, as a zip or a folder, that a
  reviewer opens in any browser: they enter their name, comment on slides (or a spot on one), and send you back a small
  comments file. "Import review comments…" puts those comments on the right slides in the Review pane. Nothing goes over
  the internet, and importing the same file twice doesn't duplicate anything. The self-hosted server keeps its review
  links.
- **A design-tool canvas for courses.** Slides, scenes, text, shapes, images, audio and video, with an outline, an
  inspector, undo and redo, autosave and a live preview.
- **Triggers, layers, states and variables.** Interactions are written as plain sentences ("jump to slide Results when
  the user clicks Submit"), with conditions, a variables manager, layers for pop-ups and feedback, and states such as
  hover, visited and selected.
- **Quizzes.** Question slides that are graded or kept as knowledge checks, with feedback and results, reported to the LMS.
- **Timeline and animation.** A timeline with cue points for every object, entrance and emphasis effects, motion paths
  and slide transitions. Animations follow the learner's reduced-motion setting.
- **Voiceover.** Generate narration from your slide text with a built-in speech engine, with synced playback.
- **Theme packs.** Restyle a whole course from a `.scormcrafttheme` file: a public, documented format with a starter pack
  and a checker (`scormcraft theme check`, `scormcraft theme pack`).
- **Storyline import.** Open a `.story` file and keep scenes, slides, text, fonts, audio, layers, states, triggers and
  quizzes, with a report of anything that changed.
- **PowerPoint import.** Bring in a `.pptx` deck as an editable course.
- **SCORM package import.** Open an existing SCORM package and get an editable course back.
- **SCORM 1.2 and SCORM 2004 export,** plus xAPI and plain HTML, with the web player built in so exported packages run on
  their own.
- **An open JSON course format** with a published schema, and a **REST API** (described in an OpenAPI file) for the same
  things the studio does.
- **Teams and review.** Organisations with owner, admin, contributor, reviewer and viewer roles, invitations by email,
  and review links so people can comment without an account.
- **Accessibility.** Pages and the player are checked against WCAG 2.2 AA, and exported courses name their language.
- **Desktop apps for Mac, Windows and Linux,** with your work kept in the system's app-data folder.

### Changed
- **Renamed from Podium to SCORMCraft.** The program, the command line, the file names and the app icon are now
  SCORMCraft's.
- **MIT licensed.** The source is open under the MIT license; bundled fonts are listed in NOTICE.
- **Your data moves with you.** The first time the new app starts, an existing Podium data folder and `podium.db`
  (with its side files) are moved to the SCORMCraft names.
- **Settings are `SCORMCRAFT_*` environment variables.** The old `PODIUM_*` names are still read when the new name is
  not set.
- **`.scormcrafttheme` is the theme pack extension.** Old `.podiumtheme` files are still accepted.
- **No avatar menu on the desktop app.** The editor and the course list no longer show a user menu or an organisation
  name there; Assets is a plain link. The web studio keeps its Account, Team and Sign out menu.
- **You will be signed out once.** Sessions are signed with the new name, so everyone signs in again after updating.

### Removed
- **Billing.** SCORMCraft is free, so there are no plans, trials, seats or payments anywhere: the Billing page, the
  "choose a plan" notices, the server's `/billing` routes and Stripe webhook, and the `STRIPE_SECRET_KEY`,
  `STRIPE_WEBHOOK_SECRET` and `SCORMCRAFT_TRIAL_DAYS` settings are gone, and no organisation is ever read-only for lack
  of a plan. Existing databases are left as they are.

### Security
- **Sign-in is rate limited.** Repeated wrong passwords, sign-up attempts and course checks are slowed down per account
  and per address, so passwords cannot be guessed in bulk and the server cannot be used to burn CPU.
- **Security headers and a content security policy** are sent with every response from the server.
- **Uploads are streamed to disk with a size limit** (100 MiB by default, `SCORMCRAFT_MAX_UPLOAD_MB`), so a large upload
  no longer fills memory.
- **Embed blocks are sandboxed.** Custom HTML in an embed runs only in published players, never in the studio, and cannot
  open connections or submit forms.
- **Session cookies are `Secure` by default,** so browsers send them only over HTTPS. The server warns if you turn this
  off on a public address.
- **Media is no longer cached as unchangeable.** Files are revalidated, so a replaced file shows up.
- **The last owner of an organisation cannot be removed or demoted,** and new accounts always belong to an organisation.
- **Course ids are private to each organisation,** so one organisation can no longer learn whether another has a course.
- **Invitations are single-use links.** Each link carries a random token that is stored hashed, works once for the
  invited address, and stops working when withdrawn, replaced or expired. Inviting someone reveals nothing about whether
  they already have an account.
- **Email sending is limited** per person, per organisation and per recipient, so open sign-up cannot be used to send spam.
- **Imports are rate limited** and only a few unpack at a time, so large imports cannot overwhelm a server.
- **Review links reach only their course's media,** not the rest of the organisation's files.
- **Review-link tokens are redacted from server logs.**
- **Variable values are escaped in exported packages,** including inside links, so a value cannot change how a page is
  built.
- **Dependencies were trimmed.** The default build leaves out an older optional network stack that had open advisories.
