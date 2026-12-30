# Player skins

A player skin puts the slide inside your own artwork: a radio, a cockpit, a
notebook. Parts of the artwork work the player, and others show where the
learner is. (The studio's own look is something else: View › Skins.)

A skin is data and pictures. Nothing in it can run: pictures are drawn as
images, where a script inside an SVG does nothing, and a key the format doesn't
know is an error.

## In a course

`theme.player.skin`, added in course format 1.9.0. All measures are in the
artwork's own pixels, from its top left.

```json
{
  "name": "Radio",
  "art": "media/radio.svg", "width": 1600, "height": 1000,
  "background": "#222222",
  "screen": { "x": 200, "y": 60, "width": 1200, "height": 675 },
  "screenColor": "#000000",
  "zones": [
    { "action": "next", "shape": "ellipse",
      "rect": { "x": 1200, "y": 840, "width": 100, "height": 100 },
      "images": { "hover": "media/next-lit.png", "pressed": "media/next-down.png" },
      "keys": ["PageDown"] }
  ],
  "displays": [
    { "shows": "counter", "rect": { "x": 700, "y": 760, "width": 200, "height": 48 },
      "color": "#c8f7c5", "background": "#0b2b12", "align": "center" }
  ],
  "font": "'Pixel', monospace",
  "click": "media/click.mp3"
}
```

- **Hot zones** (1 to 40) are buttons. `action` is `back`, `next`, `submit`,
  `menu`, `replay`, `play-pause`, `mute`, `volume-up`, `volume-down`, `captions`
  or `exit`. One must be `next`. `shape` is `rect` or `ellipse`.
- **`images`** fill the zone: `normal`, `hover`, `pressed`, `disabled`, each
  optional. A state without one keeps `normal`, else the artwork shows.
- **`label`** names the zone for screen readers, by language. Without one it has
  the action's usual name in the learner's language, which is mostly best.
- **`keys`** (up to 4) press the zone: one character, or `Enter`, `Space`, the
  arrows, `PageUp`, `PageDown`, `Home`, `End`, `F1` to `F12`. A skin's key goes
  before the course's own key triggers. The left and right arrows change slides
  without being listed.
- **Displays** (up to 12) show the `title`, the `slide`'s name, the `counter`
  ("6 / 14"), `progress` (a bar) or the `percent`.
- **`click`** plays when a zone is pressed, at the learner's volume.
- Pictures and sound are files in the course, never web addresses. Exports carry
  them.

With no hot zone for `submit`, each question keeps its own Submit button. Under
the artwork the player adds what a learner may need and the artwork can't
foresee: subtitles, the language, and "Play narration".

## On a small screen

The artwork is drawn as large as fits. When that would leave the slide less than
480 by 270 px, and on phones, the course uses its standard player instead: the
rest of `theme.player`.

## Accessibility

Hot zones are real buttons: they can be reached with Tab, have a name, and show a
ring of two colours when focused, so it can be seen on any artwork. Nothing in a
skin moves by itself. File › Accessibility also checks that

- every hot zone is at least 24 px at the smallest size the skin is shown,
- no key is a single character, which dictation can press by accident,
- displays can be read on their `background`. Without a `background` the
  artwork is behind the text, and only you can judge it.

## As a file

A `.scormcraftplayerskin` file is a zip with `skin.json`, `media/` and `fonts/`:

```json
{
  "scormcraftPlayerSkin": 1,
  "id": "radio", "version": "1.0.0", "description": "",
  "skin": { "…": "as above" },
  "fonts": [{ "id": "…", "family": "Pixel", "source": "uploaded", "url": "fonts/Pixel.woff2" }]
}
```

The limits are those of theme packs (`docs/themes/README.md`), and the click is
at most 512 KB of mp3, wav or ogg. `crates/theme-packs` reads and checks the
file. The studio has no way to choose one yet (#115): until then, set the skin
in the course's JSON.
