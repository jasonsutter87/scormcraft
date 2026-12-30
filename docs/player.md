# The learner player: layout and look as data

The player's chrome (bars, side panels, buttons) is built from `theme.player`
in the course JSON. Nothing about it is hard-coded: a theme, an author or an AI
sets this one object and the player in the browser, in a SCORM package and in
the studio's preview all draw it.

Everything is optional. `theme.player` may be missing, `{}`, or a preset name
plus a few overrides. The format follows `docs/decisions/0001`: new fields are
optional and unknown fields are dropped.

## Shape

```json
{
  "theme": {
    "player": {
      "preset": "panels",
      "regions": { "top": {}, "bottom": {}, "left": {}, "right": {}, "overlay": {} },
      "look": {},
      "phone": {}
    }
  }
}
```

- `preset`: `"panels"` (default), `"classic"` or `"minimal"`.
- `regions`: each region may set `widgets`, `collapsible`, `open`, `width`.
  Anything you leave out keeps the preset's value. `widgets` replaces the
  preset's list for that region as a whole.
- `look`: colours, radius, fonts, density, scheme.
- `phone`: what happens below the breakpoint.

Rules that are checked when a course is validated: at most 24 widgets per
region, `width` 200 to 640, `radius` 0 to 40, `breakpoint` 320 to 1200, font
lists must be plain CSS font-family lists, colours must be valid colours, and
each panel widget (`menu`, `resources`, `glossary`, `transcript`, `notes`) may
be placed once in the whole layout (after the preset is applied, so to move
`menu` to the right you also replace `left.widgets`).

## Regions

| Region | What it is |
| --- | --- |
| `top` | A bar above the slide (a `header` landmark). |
| `bottom` | A bar under the slide (playback and navigation). |
| `left`, `right` | Side panels beside the slide. Panel widgets in them become tabs. |
| `overlay` | A cluster floating over the top right of the slide. |

Region options: `collapsible` (a side region can be closed and opened),
`open` (open when the course starts), `width` (pixels, side regions only).

## Widgets

A widget is `{ "type": "<name>", ...options }`.

| type | Options | Notes |
| --- | --- | --- |
| `title` | `subtitle` (true) | Course title; the slide name under it. |
| `logo` | | `theme.logo`; nothing if the theme has none. |
| `badge` | | "Complete" once the course is. |
| `progress` | `style`: `bar` (default), `strip`, `steps`, `text`; `label` (true) | `strip` is a thin full-width line under the bar. On a phone `bar` becomes `strip`. Hidden if `navigation.showProgress` is false. |
| `slide-counter` | | "6 / 14". |
| `panel-toggle` | `target`: `left` (default), `right` | Opens and closes a side region. Hidden if the region has nothing to show. |
| `menu` | | The outline. Hidden if `navigation.showMenu` is false. |
| `resources` | | `player.resources`. Shown only if there are some. |
| `glossary` | | `player.glossary`. Shown only if there are some. |
| `transcript` | | The slide voiceover's subtitles (`audio.captions`). The current line is highlighted; click a line to jump to it. Only when the slide has subtitles. |
| `notes` | | The slide's `notes`. Only when the slide has notes. |
| `back`, `next` | `label` (localized) | |
| `submit` | `label` | Submits the slide's questions. When placed anywhere, the questions' own Submit buttons are hidden. |
| `exit` | `label` | Asks "Leave the course?", ends the LMS session if there is one. |
| `play-pause`, `replay` | | Pause, resume or restart the slide's timeline and voiceover. |
| `volume` | | Mute button and a slider. |
| `speed` | | Cycles 1x, 1.25x, 1.5x, 2x, 0.75x. |
| `cc` | | Subtitles on or off, and an Aa button for their size, colours and place. Only on slides that have subtitles; a slide whose only subtitles are a video's gets just the Aa button. |
| `seekbar` | | The slide's timeline, a keyboard-operable slider. |
| `narration-prompt` | | "Play narration", when the browser wouldn't start the voiceover. |
| `spacer` | | Pushes what follows to the end of the row. |

A panel widget (`menu`, `resources`, `glossary`, `transcript`, `notes`) placed in
`top`, `bottom` or `overlay` becomes a button that opens the panel as a dialog.
In `left`/`right` several panels become tabs; one panel has no tab bar. Other
widgets in a side region sit in a row above the tabs.

Every control the player had before this format is a widget, so each can be
placed or left out.

## Glossary words on the slide

The first whole-word appearance of each `player.glossary` term in a text block
is marked, in any case. Pointing at it shows the definition; a click, tap,
Enter or Space opens it in a card, which Escape closes. Links, and texts that
are themselves clickable, are left alone. `player.glossaryInText: false` turns
this off.

## What the learner's choices do

The learner's subtitle size, colours and place go over the author's
`player.captionStyle`. In an exported or published course, those, the subtitle
switch, the volume and the speed are kept in the browser's local storage
(`scormcraft.learner`) and used the next time any course from the same address
opens. They are never sent to the LMS. A choice is only used if the layout has
the control to change it back; being muted is not kept. The studio's previews
keep nothing, so an author sees the course as designed.

## Languages

A course with something on its slides in more than one language has a language
picker at the end of the top bar, or of the bottom bar when there is no top one.
It isn't a widget; a layout with neither bar has no picker. Changing the
language starts the player over in it on the same slide, with the answers, the
score and the LMS session as they were; a narrated slide plays from its start.
The course opens in its own language, or the one the learner last picked. What
has no translation shows in the course's own language. Slide and scene names
have only one.

## When the connection drops

With `player.worksOffline`, an export (SCORM, xAPI or website) carries
`scormcraft-offline.js`, a service worker for the package's own folder. When the
course opens, it saves the package's files in the learner's browser. The network
still comes first; a saved copy is used only when the host can't be reached.
Browsers run service workers on `https` addresses only, and may refuse in private
windows or sandboxed frames; the course then plays as usual, without the copy.
Files on other sites (a YouTube video, a picture by address) are not saved, and
a file that isn't the size it was exported at (a sign-in page, say) isn't either.
A later export without the setting removes the copy the next time it is opened.

In an LMS, with or without that setting, the player says when the connection
drops and returns. xAPI statements and the saved place wait in the page and are
sent in order once the LRS answers; they name the learner, so they are never
written to the device and are lost if the window is closed first. A SCORM LMS is
given the learner's progress again. Leaving while offline asks the learner to
keep the window open instead of ending the session. After that, the exit page
says whether the progress is on its way, saved, still waiting, or was not
accepted, and the window closes itself only once it is saved.

## Look

All optional. Colours left out come from the theme and the scheme.

| Field | Meaning |
| --- | --- |
| `background` | Behind the panels and slide. |
| `surface` | Bars, panels, cards. |
| `text`, `muted` | Main and secondary text. |
| `line` | Borders, the progress track. |
| `primary` | Buttons, progress fill, current item. Default: `theme.colors.primary`. |
| `onPrimary` | Text on `primary`. Default: black or white, whichever reads better. |
| `soft` | Tint for the current item. Default: a mix of `primary` and `surface`. |
| `radius` | Pixels, 0 to 40. 24 or more makes buttons pills. Default 8. |
| `font`, `headingFont` | CSS font-family lists. |
| `density` | `comfortable` (floating cards, 44px controls) or `compact` (flush panels, 36px controls). |
| `scheme` | `auto` (follows the learner), `light`, `dark`. |

Colour fields are plain colours today. Once theme packs land they also accept
`var(--pd-<key>)` theme references. `theme.playerChrome` (`background`,
`foreground`, `progressBar`) is read as the fallback for `surface`, `text` and
the progress fill.

## Phone

| Field | Meaning |
| --- | --- |
| `breakpoint` | Width in px below which the phone layout applies (760). |
| `panels` | `drawer` (from the left, default) or `sheet` (from the bottom). |
| `bottomBar` | Move the playback and navigation controls to a bottom bar (true). |

On a phone the left and right regions become a modal drawer or sheet opened by
`panel-toggle`, subtitles show under the slide, and controls (`back`, `next`,
`play-pause`, `seekbar`, ...) join the bottom bar.

On a phone held upright, a slide built in flow layout (a `row`, `column` or
`grid` container at the stage's top-left corner) is reflowed instead of
scaled: it is laid out 480 stage pixels wide, rows stack, grids become one
column, text grows to fit, and the page scrolls, with the question or results
panel after it. Other slides keep the stage's shape. The rules are in
[decision 0004](decisions/0004-phone-reflow.md).

## Presets

### `panels` (default)

Top bar with menu button, logo, title, progress and exit; a left panel with
Menu, Resources, Glossary and Transcript tabs; a control bar under the slide.

```json
{ "theme": { "player": { "preset": "panels" } } }
```

Spelled out, this is the same as:

```json
{
  "preset": "panels",
  "regions": {
    "top": { "widgets": [
      { "type": "panel-toggle", "target": "left" }, { "type": "logo" },
      { "type": "title", "subtitle": true },
      { "type": "progress", "style": "bar", "label": true }, { "type": "exit" }
    ] },
    "bottom": { "widgets": [
      { "type": "seekbar" }, { "type": "slide-counter" }, { "type": "play-pause" },
      { "type": "replay" }, { "type": "cc" }, { "type": "volume" },
      { "type": "narration-prompt" }, { "type": "back" }, { "type": "next" }
    ] },
    "left": { "widgets": [ { "type": "menu" }, { "type": "resources" }, { "type": "glossary" }, { "type": "transcript" } ],
              "collapsible": true, "open": true, "width": 320 }
  }
}
```

### `classic`

The layout before this format existed: one bar, a thin progress strip, a menu
that opens on demand.

```json
{ "theme": { "player": { "preset": "classic" } } }
```

### `minimal`

The slide and a slim bottom bar.

```json
{ "theme": { "player": { "preset": "minimal" } } }
```

## Skins

`skin` plays the slide inside your own artwork, with parts of it that work the
player. See [player-skins.md](player-skins.md).

## Recipes

A client's brand colour, rounded, with the transcript on the right:

```json
{
  "preset": "panels",
  "regions": {
    "left": { "widgets": [ { "type": "menu" }, { "type": "resources" }, { "type": "glossary" } ] },
    "right": { "widgets": [ { "type": "transcript" } ], "open": false }
  },
  "look": { "primary": "#b54708", "radius": 24, "font": "'Plus Jakarta Sans', system-ui" }
}
```

A kiosk with no navigation chrome, only the slide and a Next button:

```json
{
  "preset": "minimal",
  "regions": { "bottom": { "widgets": [ { "type": "spacer" }, { "type": "next" } ] } }
}
```

A dark player that starts with the menu closed and puts Exit and Submit up top:

```json
{
  "preset": "panels",
  "regions": {
    "left": { "open": false },
    "top": { "widgets": [ { "type": "panel-toggle" }, { "type": "title" }, { "type": "spacer" },
                          { "type": "submit" }, { "type": "exit", "label": { "en": "Leave" } } ] }
  },
  "look": { "scheme": "dark", "density": "compact" }
}
```

## Slide content that the player styles

- **Layers:** a layer that is a dialog gets a close button (unless the course
  already hides it with a trigger), Escape closes it, focus moves into it and
  comes back.
- **Quiz feedback:** a checked answer opens a feedback dialog: Correct or Not
  quite, the author's feedback text, then Continue or Try again. After the last
  try the right answer is marked.
- **Video:** the `video` block takes optional `chapters`:
  `[{ "atSec": 0, "title": "Why it matters" }]`.
  Chapters show as ticks and a list; the transcript is read from the video's
  caption tracks.

## Where it lives

- Schema, presets, validation, tests: `crates/core/src/schema/player_layout.rs`.
- The chrome: `crates/player-ui` (`chrome.rs`, `panels.rs`, `shell.rs`, `look.rs`, `player.css`).
- Studio: File, then Player.
