# Player skins

A player skin puts the slide inside your own artwork: a radio, a cockpit, a
notebook. Parts of the artwork work the player, and others show where the
learner is. (The studio's own look is something else: View › Skins.)

A skin is data and pictures. Nothing in it can run: pictures are drawn as
images, where a script inside an SVG does nothing, and a key the format doesn't
know is an error.

## In the studio

File › Player has a **Skin** card. Take a built-in skin, Pocket (a wide handheld
console) or Brick (an upright grey one), both with a green screen, start from a picture (SVG, PNG, JPEG or GIF), or open a `.scormcraftplayerskin` file. **Edit the skin…** shows the artwork with
its parts on it: drag them, or select one and use the arrow keys or type its
place. There you also choose what each hot zone does, its keys and pictures, add
displays, and give the screen the look of an old display. **Try it** plays the
course in the skin. **Save as a file…** makes a file to use in other courses,
with the skin's pictures, sound and uploaded fonts in it.

A small picture is drawn 1600 px long, so that there is room to place things on
it. New artwork for a skin keeps every part in its place.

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
  "filter": { "shades": ["#0f380f", "#1d4a1d", "#8bac0f", "#9bbc0f"], "scanlines": 0.15 },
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

- **`filter`** makes the slide look as on an old display. See below.

## Screen filters

A filter changes how the slide looks on the screen, not the course. It needs at
least one of these, and they can be combined:

- `shades`: the only colours there are, 2 to 8 `#rrggbb` from the darkest to the
  lightest. Each part of the slide gets the one for how light it is. Four greens
  make an old handheld's display; black, greys and white make a grey one.
- `pixels`: the size of a dot, 2 to 40 px of the artwork.
- `scanlines`: how dark the lines across the screen are, up to 0.5.

Questions beside the slide, dialogs and the skin itself stay clear; a question
placed on the slide is part of it. The learner can turn the filter off with
**Screen effect** under the artwork. It starts off for a learner whose device
asks for more contrast, and in a course set to high contrast.

## The rest of the player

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
- text can still be read through a filter: its shades must keep enough contrast,
  and it must be at least 12 dots high,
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
file.

## Making one with an AI assistant

An assistant connected to SCORMCraft (`docs/mcp.md`) can make a skin from a
description. How it goes about it:

1. Draw the artwork as SVG files in a folder: `media/shell.svg` for the whole
   object with its buttons, and a small one for each button when `hover` and
   when `pressed`. An original design, without a brand's name, logo or exact
   shape. A script in a picture does nothing, and a picture can't load another
   file or a font, so draw any lettering as shapes or use a common font.
2. Give the screen the slides' own shape (the stage size, mostly 16:9) and most
   of the artwork: 1200 by 675 on artwork 1600 wide is a good size. The skin is
   only used where the slide gets at least 480 by 270 px.
3. Write `skin.json` beside `media/`, as under *As a file*. Each zone's `rect`
   is where its button is in the artwork, and its pictures fill that `rect`, so
   give each picture the same `viewBox` as the button has room. Leave out
   `label`: the usual names are translated.
4. `skin_apply` with the folder puts it in a course and lists what is wrong.
   Then look: `skin_picture` with `zones: "parts"` shows whether the zones and
   the screen lie on the artwork, and `"pressed"` whether the pictures fit.
5. Look at a slide with a lot of text through a filter. Four shades far apart
   can be read, and `pixels` mostly can't be above 3 or 4.
6. `skin_check` with an `output` makes the file to share.
