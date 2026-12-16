# SCORMCraft theme packs (format 1)

A **theme pack** is one file, `Something.scormcrafttheme`, that gives a SCORMCraft
organisation a look and a set of ready-made slides:

- a **theme**: colours, fonts and the default background of every slide;
- **colourways**: named palettes. Switching colourway recolours every slide
  that uses theme colours, in one click;
- **fonts**: the font files, bundled in the pack;
- **slide templates**: finished slides (cover, section divider, steps,
  checklist, quiz...) that authors insert from **New slide**;
- **layouts**: templates with no words of their own. A pack with layouts
  lays out **every slide of a course** when it is applied, and changing to
  another pack lays them all out again in that pack's layouts. The course's
  words never change. See [layouts](#layouts).

This document is the format. It doesn't matter what made a pack: a text
editor, a script, a design tool's export or Claude. SCORMCraft checks every pack
the same way on import and refuses one that breaks a rule, giving the path of
each problem (`/templates/2/slide/blocks/0/fill: ...`). `scormcraft theme check`
runs the same checks on your own computer ([making and checking a
pack](#making-and-checking-a-pack)).

Contents: [how it fits together](#how-it-fits-together) ·
[the file](#the-file) · [theme.json](#themejson) · [colours](#colours) ·
[fonts](#fonts) · [slides and the stage](#slides-and-the-stage) ·
[text](#text-blocks-and-the-html-they-allow) ·
[quiz, checklist and other templates](#template-recipes) ·
[layouts](#layouts) · [limits](#limits) ·
[making and checking a pack](#making-and-checking-a-pack) ·
[versions of the format](#versions-of-the-format) ·
[common errors](#common-errors)

The studio can make one too: **New slide > Save this slide to a theme** puts a
slide and the course's components into a new theme or one of your own, and
offers the `.scormcrafttheme` file to share.

What there is to work from:

- **[`starter/`](starter/)**: a complete pack folder to copy. It has system
  fonts, a light and a dark colourway, and a layout for every category.
- **[`theme-pack.schema.json`](theme-pack.schema.json)**: the JSON Schema for
  `theme.json`, published at
  `https://tryscormcraft.com/schemas/theme-pack/1.json`.
- **`crates/theme-packs/packs/`**: the packs SCORMCraft ships (Field Manual, Soft
  Modern, Trail Guide), made by `crates/theme-packs/tools/layouts.py`.
- **`crates/theme-packs/testdata/sample/`**: the small pack SCORMCraft's tests use.
- **[Making a pack with Claude](with-claude.md)**: how to ask Claude for a pack
  from a design.

## How it fits together

1. Someone imports the `.scormcrafttheme` file (**Courses > Import theme**, or
   `POST /api/v1/tenants/{tenant}/themes`). SCORMCraft checks it, stores the fonts
   and images as the organisation's assets (tagged `theme:<id>`), and stores
   the pack for the **whole organisation**.
2. In a course, **Design > Theme Library** shows the pack. **Apply to this
   course** copies the pack's theme into the course, adds its fonts to the
   course, and remembers which pack and colourway it came from
   (`theme.pack`). The course keeps working even if the pack is later replaced
   or deleted. Applying also **restyles the slides**, in the same undo step:
   - Every fixed colour becomes the course's theme colour it is closest to,
     and every fixed font becomes the theme's heading or body font. That way
     slides made before themes, and imported ones, change with the new theme.
   - Text takes the pack's text style for its role (Display, Heading, Card
     title, Body, Label) and buttons take its button style (Primary). The
     style's font, weight and spacing are copied in; sizes are kept, because
     the slides' boxes were laid out for them.
   - The pack's player layout replaces the course's. A pack without one leaves
     the course's own layout alone.
   - If the pack has [layouts](#layouts), every slide is **laid out again** in
     the pack's layout for its kind (cover, section, steps...). Its words,
     pictures, buttons, animations and triggers stay; its positions, sizes,
     panels and background come from the layout.

   The code is `crates/theme-packs/src/restyle.rs` and
   `crates/designs/src/layout.rs`.
3. A course that uses a pack gets that pack's templates on **New slide**,
   grouped by category, drawn as thumbnails. Inserting one copies the slide
   into the course with new ids.
4. Choosing another colourway (Design > Colourway) is one undoable edit. Every
   colour written as `var(--pd-...)` changes; colours written as `#hex` do
   not. **That is why templates must use theme colours.**
5. Importing a pack with the same `id` and a newer `version` replaces it.
   Courses already using it keep their copy until the author applies the
   update.

SCORMCraft also ships built-in packs; every organisation gets them. An
organisation can delete one, and it stays deleted, or replace one by importing
a pack with the same `id` (any `version`), which is then its own.

## The file

A zip with this layout. `theme.json` must be at the **top level** of the zip,
not inside a folder.

```
Field Manual.scormcrafttheme        (a zip)
  theme.json                    required
  fonts/Archivo-Variable.woff2  every font file theme.json names
  media/cover-art.png           every image theme.json names
```

- Only `theme.json`, `fonts/` and `media/` are read. Other files (and
  `__MACOSX/`, `.DS_Store`) are ignored.
- Fonts: `.woff2` (preferred), `.woff`, `.ttf`, `.otf`. SCORMCraft checks the
  file's first bytes, so a renamed HTML page or a font saved as the wrong type
  is refused.
- Images: `.png`, `.jpg`/`.jpeg`, `.gif`, `.webp`, `.avif`, `.svg`.
- Inside `theme.json`, a file is referred to by its path in the zip, written
  out in full as a JSON string: `"fonts/Archivo-Variable.woff2"`,
  `"media/cover-art.png"`. Every file mentioned must exist in the zip. On
  import SCORMCraft swaps these paths for the uploaded assets' paths.
- Make the zip with `scormcraft theme pack <folder>`, which checks the pack first.
  Any zip tool also works if `theme.json` ends up at the top: run
  `zip -r "../Field Manual.scormcrafttheme" theme.json fonts media` **inside** the
  pack folder (leave out `fonts` or `media` if the pack has none).

## theme.json

```json
{
  "$schema": "https://tryscormcraft.com/schemas/theme-pack/1.json",
  "scormcraftThemePack": 1,
  "id": "field-manual",
  "name": "Field Manual",
  "version": "1.0.0",
  "description": "Bold, condensed type on warm paper.",
  "theme": { "...": "a SCORMCraft Theme, see below" },
  "colorways": [
    { "id": "housing", "name": "Finding Housing",
      "palette": { "accent": "#F4A259", "tint": "#FFF1E6" } }
  ],
  "fonts": [
    { "id": "6f1d3a52-0c1e-4f8e-9a52-2b7d4a1c9e10",
      "family": "Archivo", "source": "uploaded",
      "weights": ["400", "900"], "italic": false,
      "url": "fonts/Archivo-Variable.woff2", "fallback": "sans-serif" }
  ],
  "templates": [
    { "id": "cover", "name": "Course cover", "category": "cover",
      "description": "Title, subtitle and a colour band.",
      "slide": { "...": "a SCORMCraft Slide, see below" } }
  ]
}
```

| Field | Rule |
| --- | --- |
| `$schema` | Optional. The schema's URL, so an editor checks the file as you type. SCORMCraft ignores it. |
| `scormcraftThemePack` | The number `1`: the version of this format. |
| `id` | `[a-z0-9-]`, 1 to 64 characters. Stable forever: it is how SCORMCraft knows two files are versions of the same pack. |
| `name` | 1 to 200 characters. Shown to authors. |
| `version` | `major.minor.patch`, numbers only (`1.0.0`). Raise it whenever you re-issue the pack; an import only replaces a pack when the version is higher. |
| `description` | Optional text. |
| `theme` | A SCORMCraft theme, below. Leave out `theme.pack`: SCORMCraft sets it. |
| `colorways` | Optional. Up to 24. Each has a unique `id` (`[a-z0-9-]`), a `name`, and a `palette`. |
| `fonts` | Optional. Up to 16 font entries. |
| `templates` | Optional. Up to 100. Each has a unique `id` (`[a-z0-9-]`), a `name`, a `category`, an optional `description`, and a `slide`. |
| `components` | Optional. Up to 100. Each has an `id` (a UUID), a `name`, a `width` and `height`, and `blocks` placed from its top left corner. Authors add them from **Insert > Components**, and a template's slide may hold one (`"type": "component-instance"`, `"componentId"`). Needs SCORMCraft 0.2.2; older versions refuse a pack that has any. |

**Unknown keys at the top level, in a colourway or in a template are
errors**, so a misspelt `"temlpates"` is caught instead of silently dropped.
`$schema` is the only exception.

### The theme

`theme` is SCORMCraft's own `Theme`:

```json
{
  "id": "field-manual",
  "name": "Field Manual",
  "colors": {
    "primary": "#1D2B3A", "secondary": "#4D5B6A", "accent": "#F4A259",
    "background": "#FBF7F0", "surface": "#EFE7DA",
    "text": "#1D2B3A", "textLight": "#5C6B80",
    "success": "#2A9D8F", "error": "#C0392B", "warning": "#E9A23B",
    "palette": { "tint": "#FFF1E6", "ink": "#101820" }
  },
  "fonts": { "heading": "Archivo", "body": "Archivo" },
  "backgroundStack": { "mode": "replace", "layers": [ { "kind": "color", "value": "var(--pd-background)" } ] }
}
```

- `colors` holds the ten fixed colours plus an optional `palette` of your own
  named colours. Every key is optional and defaults to SCORMCraft's default theme;
  **set all ten**, so the pack looks the same wherever it is used.
- `fonts.heading` and `fonts.body` are font family names: use the `family` of
  one of the pack's `fonts`.
- `backgroundStack` (optional) is a background every slide inherits unless it
  sets its own. Keep it to colours and gradients written with theme colours.
- `textStyles` and `buttonStyles` (optional lists) are named presets. Name
  text styles by role so restyling can match them: `Display`, `Heading`,
  `Card title`, `Body`, `Label`. Name the main button style `Primary`. In the
  studio, the Format pane's **Theme style** picker applies one to the selected
  text or button, size and colour included. The block remembers it in
  `style.preset`.
- `questionChrome` (optional) styles the player's question panel:
  `optionRadius`, `optionBorderColor`, `optionSelectedFill`,
  `headerFill` with `headerHeight`, a band across the panel's top,
  `submitLabel`, the Submit button's text, and `decoration`, a picture behind
  the question (`position`: `top-right`, `bottom-left` or `watermark`). Fills
  can be gradients. Authors can change all of it on the Player page.
- `player` (optional) is the learner player's layout and look (see
  `docs/player.md`): a preset, regions, and colours, corners and fonts.
- Colours in `playerChrome`, `questionChrome` and `player` may name theme
  colours (`var(--pd-ink)`): the player defines them on its root.

## Colours

Every colour in a slide (fills, borders, outlines, shadows, text colour,
gradient stops, backgrounds) is one of:

- `#rgb`, `#rrggbb`, `#rrggbbaa`
- `rgb()`/`rgba()`, `hsl()`/`hsla()`
- `transparent`, `currentColor`
- **`var(--pd-<name>)`**: a theme colour.

`var(--pd-<name>)` must be written exactly like that. The name is
`[a-z][a-z0-9-]{0,31}`. No fallback (`var(--pd-x, red)` is refused), no
spaces, nothing around it. Other CSS colour names (`red`) and other functions
(`calc`, `color-mix`) are refused.

The names available:

| Name | Is |
| --- | --- |
| `--pd-primary` `--pd-secondary` `--pd-accent` `--pd-background` `--pd-surface` `--pd-text` `--pd-text-light` `--pd-success` `--pd-error` `--pd-warning` | The ten fixed colours of the theme. |
| `--pd-<key>` | Every key of `theme.colors.palette` (and of the chosen colourway). |

A palette key with the same name as a fixed colour (`accent`, `background`,
`text-light`...) **replaces** that fixed colour. That is how a colourway
changes the accent.

### Colourways

A colourway is a `palette` of any of those names. Choosing it merges the
palette over the theme's: names it lists change, names it doesn't list keep the
pack's own value. List the same names in every colourway so they swap cleanly,
and put every name a template uses in `theme.colors` (as a fixed colour or in
`palette`) as the default.

### Rules of thumb for designing with colours

1. **Never write a `#hex` for something that should change with the
   colourway.** Backgrounds, accents, tinted panels, headings and body text all
   use `var(--pd-...)`. Use a literal hex only for colours that must never
   change (white text on a photo, a brand logo).
2. Decide the roles first: `background` is the page, `surface` a card on it,
   `text` and `text-light` the ink, `primary` the dominant brand colour,
   `accent` the highlight. Add palette keys (`tint`, `ink`, `band`...) for
   anything else, and give them meaningful names.
3. Check contrast for **every** colourway: text on `background`, on `surface`,
   on `primary` and on `accent`.
4. Semi-transparent colours are fine as a literal (`rgba(0,0,0,.4)`), but a
   `var()` cannot take an alpha: make a palette colour for a tint instead, or
   use the block's `opacity`.
5. `var()` is defined on the slide. It does not work inside the content of an
   `svg` block's markup, inside SVG image files, or inside an `embed` block's
   HTML (those are separate documents). Draw shapes with `shape` blocks, or put
   the colour in the file.

## Fonts

SCORMCraft never loads fonts from Google or any other site (the server's content
security policy forbids it). A pack that needs a typeface **brings the font
file**:

```json
{ "id": "6f1d3a52-0c1e-4f8e-9a52-2b7d4a1c9e10",
  "family": "Archivo", "source": "uploaded",
  "weights": ["400", "900"], "italic": false,
  "url": "fonts/Archivo-Variable.woff2", "fallback": "sans-serif" }
```

- `id`: a UUID (lowercase hex, `8-4-4-4-12`), unique in the pack. Make one up;
  `uuidgen | tr A-Z a-z` or `crypto.randomUUID()` will do.
- `family`: the name text uses. It is what `theme.fonts.heading` / `body` and
  a text block's `fontFamily` say.
- `source`: always `"uploaded"`. (`"google"` is refused.)
- `weights`: from `"100"` to `"900"`. **One weight** means a single static
  file (that weight). **Two or more** means a *variable* font file and covers
  the range from the lowest to the highest listed. A family with separate
  files for regular and bold is two entries with the same `family`, one weight
  each, and `italic: true` for the italic files.
- `url`: `fonts/<file>` as it is in the zip (no subfolders).
- `fallback`: `serif`, `sans-serif`, `monospace`, `cursive` or `system-ui`, used
  while the file loads and if it fails. Anything else is read as `sans-serif`.
- Only ship fonts the designer is licensed to embed. Keep files small (subset
  to the languages needed; `.woff2` is the smallest).

To use the fonts in slides, write the text blocks' `fontFamily` as one of:

- `"var(--pd-font-heading)"` or `"var(--pd-font-body)"`. These follow the
  theme's `fonts.heading` / `fonts.body`, with the fallback above. **Prefer
  these**, so changing the theme's fonts changes every slide.
- a family name such as `"Archivo"` (SCORMCraft adds `sans-serif` as fallback).

If you don't have the font files, use a font that is on every computer
(`Arial`, `Georgia`, `Verdana`, `Trebuchet MS`, `Courier New`...), leave
`fonts` empty, and say so in the description.

## Slides and the stage

A template's `slide` is a SCORMCraft `Slide`.

- **The stage is 1280 x 720 pixels** (16:9) unless the course changes its
  size; the other sizes SCORMCraft offers are 1024 x 768 (4:3) and 1280 x 800
  (16:10). Design templates for 1280 x 720. The player scales the whole stage
  to fit the window; a template is not re-laid-out for other sizes.
- **Positions are absolute.** A block's `position` is its top-left corner in
  stage pixels, measured from the stage's top-left; `size` is its width and
  height in stage pixels. There is no flow layout, no margins and no
  percentages. Rotation (`rotation`, degrees) happens around the block's
  centre. Children of a `group` are positioned relative to the group's
  top-left.
- **Stacking**: blocks are drawn in order of `layerOrder` (an integer, higher
  is on top; default 0). Blocks with the same `layerOrder` are drawn in array
  order, later on top. Set `layerOrder` explicitly (0, 1, 2...) on anything
  that overlaps.
- **Ids**: the slide, each block, trigger and layer needs an `id`: a UUID
  (`8-4-4-4-12` hex digits), optionally with a lowercase prefix and a hyphen
  in front (`text-5f0c...`). Make them unique within the slide. SCORMCraft
  replaces all of them when an author inserts the template, so the values don't
  matter, but they must be well-formed.

### The slide

```json
{
  "id": "5a000001-0000-4000-8000-000000000001",
  "name": "Course cover",
  "type": "content",
  "background": { "color": "var(--pd-tint)" },
  "blocks": [ ... ]
}
```

| Field | Notes |
| --- | --- |
| `name` | The slide's name in the slide pane. 1 to 200 characters. |
| `type` | `"content"`, `"quiz"` or `"results"`. Not `"quiz-pool"`: it points at a question pool the course doesn't have. |
| `background` | `{ "color": "..." }` for a plain background. For layers use `backgroundStack` (`{ "mode": "replace", "layers": [...] }`, layers of kind `color`, `gradient`, `image`, `pattern`). Leave both out to inherit the theme's. |
| `blocks` | The content, in the order above. |
| `notes` | Optional speaker notes. |
| `transition` | Optional: `{ "type": "fade", "duration": 300 }`. Types: `none fade slide-left slide-right slide-up slide-down zoom zoom-out flip rotate cube cover uncover push morph dissolve`. |

A template must be **self-contained**. It is checked as a slide in a course of
its own, so anything that points outside the slide fails: no variables
(`setVariable`, conditions), no `component-instance`, `character` or
`template-instance` blocks, no `goToSlide` to another slide, no `slideMasterId`.
References inside the slide (a trigger on a block of the same slide) are fine.
`button` blocks with `nextSlide` / `prevSlide` actions are fine.

### Blocks

Every block has `id`, `type`, `position` (`{x, y}`), `size` (`{width, height}`)
and any of the shared fields:

| Field | Meaning |
| --- | --- |
| `fill` | A colour. The surface of a `shape` or `button`. |
| `background` | A fill object that wins over `fill`: `{ "kind": "solid", "color": "..." }`, `{ "kind": "linear-gradient", "angle": 90, "stops": [{ "color": "...", "offset": 0 }, { "color": "...", "offset": 1 }] }` (also `radial-gradient`, `conic-gradient`) or `{ "kind": "image", "src": "media/x.png", "fit": "cover", "position": "center" }`. 2 to 10 stops, offsets 0 to 1. |
| `border` | `{ "width": 2, "style": "solid", "color": "...", "radius": 12 }`. `style`: `solid dashed dotted none`. `radii` `{ "tl", "tr", "br", "bl" }` sets corners separately. |
| `shadow` | `{ "offsetX": 0, "offsetY": 8, "blur": 24, "spread": 0, "color": "rgba(0,0,0,.18)", "inset": false }`. |
| `opacity` | 0 to 1. |
| `rotation` | Degrees, 0 to 360. |
| `layerOrder` | Stacking, above. |
| `a11y` | Optional accessibility settings for the block. |

The blocks worth using in templates:

- **`text`**: `content` is `{ "en": "<p>HTML</p>" }` and `style` is the text
  style (below).
- **`shape`**: `shape` is `rectangle`, `circle`, `triangle`, `rightTriangle`
  (the right angle at the bottom left), `line`, `arrow` or `star`. Colour it with `fill` (or `background`); give a rectangle rounded
  corners with `border.radius` (set `border.width: 0` for no outline). A bare
  shape with no `fill` is light grey.
- **`image`**: `src` is `media/<file>` from the pack (or an `https://` URL),
  `alt` is `{ "en": "description" }` (use `""` for pure decoration), `fit` is
  `cover`, `contain`, `fill` or `none`.
- **`button`**: `label` `{ "en": "Continue" }`, an optional `style` (a text
  style), and `action` `{ "type": "nextSlide" }` (or `prevSlide`).
- **`group`** / **`container`**: hold `children`, which are positioned relative
  to the group.
- Use `video`, `audio`, `hotspot`, `marker`, `slider`, `dial`, `scroll-panel`,
  `svg` and `embed` only when a template needs them.

### Text style

`style` on a `text` block (all optional):

| Key | Values |
| --- | --- |
| `fontFamily` | `"var(--pd-font-heading)"`, `"var(--pd-font-body)"` or a family name. |
| `fontSize` | Pixels, up to 1000. |
| `fontWeight` | `"100"` to `"900"` (a string). |
| `fontStyle` | `normal`, `italic`. |
| `color` | A colour, usually `var(--pd-text)`. |
| `textAlign` | `left`, `center`, `right`, `justify`. |
| `verticalAlign` | `top`, `center`, `bottom` (where the text sits in the box). |
| `lineHeight` | A multiple of the font size, e.g. `1.2`. |
| `letterSpacing` | Pixels, e.g. `-1` or `2`. |
| `textTransform` | `none`, `uppercase`, `lowercase`, `capitalize`. |
| `textDecoration` | `none`, `underline`, `line-through`. |
| `textShadow` | A shadow object, as above. |
| `overflow` | Omit to clip text that doesn't fit. `expand-x`, `expand-y`, `expand` let the box grow. |

Text that doesn't fit its box is **clipped**. Make boxes tall enough for the
longest text an author is likely to type, and size fonts with that in mind.

## Text blocks and the HTML they allow

A text block's `content` is HTML per language: `{ "en": "<p>Title</p>" }`. Write
English under `"en"`; the studio files it under the course's language when a
template is inserted into a course in another language. SCORMCraft cleans the HTML
every time it draws it:

- **Tags**: `p br span div strong b em i u s sub sup small mark a ul ol li h1
  h2 h3 h4 h5 h6 blockquote code pre hr`. Anything else (`img`, `table`,
  `script`, `iframe`, `style`, `button`, `font`...) is removed.
- **Attributes**: only `style` (on any tag) and `href` (on `a`). Links must be
  `https://` or `mailto:`; they open with `rel="noopener noreferrer"`. No
  `class`, `id`, `onclick` or relative links.
- **Inline `style`** keeps only these properties, each with a value of the
  right shape; anything else is dropped:

  | Property | Value |
  | --- | --- |
  | `color`, `background-color` | A colour: any of the forms above, including `var(--pd-...)`. |
  | `font-size`, `letter-spacing`, `line-height` | A number with a unit: `px`, `em`, `rem` or `%` (e.g. `28px`, `1.2em`). |
  | `font-weight` | `normal`, `bold`, or `100` to `900`. |
  | `font-style` | `normal`, `italic`. |
  | `text-decoration` | `none`, `underline`, `line-through`, `overline`. |
  | `text-align` | `left`, `center`, `right`, `justify`. |
  | `text-transform` | `none`, `uppercase`, `lowercase`, `capitalize`. |
  | `vertical-align` | A keyword such as `super`. |

  There is **no `font-family`** in inline styles: set the font on the block's
  `style.fontFamily`. If a heading and a body need different fonts, use two
  text blocks.
- Paragraph spacing comes from `lineHeight` and from the block layout, not from
  CSS margins. Prefer one text block per piece of text over one block with many
  paragraphs, so each can be positioned and sized exactly.
- Use `<br>` for a line break and `<strong>`/`<em>` for emphasis. Bullets are
  real lists (`<ul><li>`), or separate text blocks next to small shapes when
  the design needs a custom marker.
- Write **placeholder text that shows the design** ("Course title",
  "Section title"), not lorem ipsum, so an author knows what to replace.

## Template recipes

Categories: `series`, `cover`, `divider`, `concept`, `steps`, `checklist`,
`quiz`, `summary`, `other`. They only group templates in the New slide menu.
A good pack covers most of them:

| Category | Use |
| --- | --- |
| `cover` | The course opening: title, subtitle, art. |
| `divider` | A section break: number and section title. |
| `concept` | Explaining one idea: heading, body, a picture or callout. |
| `steps` | A numbered process (3 or 4 steps in a row or a column). |
| `checklist` | A list of things to do or check. |
| `quiz` | A knowledge check (a real question slide, below). |
| `summary` | Recap and next steps; often the last slide. |
| `series` | A slide that repeats through a course (lesson 3 of 8, a case study page). |
| `other` | Anything else. |

Give each template a `name` an author recognises and a one-line `description`.
Template `id`s are `[a-z0-9-]` and unique in the pack.

### Quiz templates

A quiz template is a **real question slide**: `"type": "quiz"` with a
`question`. The player draws the question itself (prompt, choices, Submit,
feedback) in its own styled panel **below** the slide, so the slide's blocks are
the *frame*: a header band, a title such as "Knowledge check", an illustration.
Don't redraw the answers in blocks.

```json
{
  "id": "5a000009-0000-4000-8000-000000000009",
  "name": "Knowledge check",
  "type": "quiz",
  "blocks": [ "...header band and title..." ],
  "question": {
    "id": "5a00000a-0000-4000-8000-00000000000a",
    "type": "multiple-choice",
    "prompt": { "en": "Which option is correct?" },
    "points": 10,
    "allowMultiple": false,
    "choices": [
      { "id": "5a00000b-0000-4000-8000-00000000000b", "text": { "en": "The first option" }, "correct": true },
      { "id": "5a00000c-0000-4000-8000-00000000000c", "text": { "en": "The second option" }, "correct": false }
    ],
    "feedback": { "correct": { "en": "Right." }, "incorrect": { "en": "Not quite." } }
  }
}
```

The question types (`type`), each with placeholder content the author will
replace:

| `type` | Needs |
| --- | --- |
| `multiple-choice` | `choices` (2 to 50, each `id`, `text`, `correct`; **at least one correct**) and `allowMultiple` (true for "select all that apply"). |
| `true-false` | `correctAnswer`: `true` or `false`. |
| `matching` | `pairs` (2 to 50): `{ "id", "prompt": {"en"}, "match": {"en"} }`. |
| `fill-in-blank` | `acceptedAnswers` (1 to 50): `{ "value": "answer" }`; `caseSensitive`. |
| `drag-drop` | `zones` `{ "id": "zone-a", "label": {"en"} }` and `items` `{ "id", "label": {"en"}, "zone": "zone-a" }`; every item's `zone` names a zone. |

Every question has `id`, `prompt` (`{ "en": "..." }`) and optional `points`
(default 10), `feedback`, `maxAttempts`. A results slide is
`"type": "results"` (with optional `showScore`, `showPassFail`, `retryAllowed`,
`maxRetries`); the player draws the score; the blocks are the frame.

### Checklist templates

There is no checklist block. Build the look from blocks and, if it should be
interactive, from a real question:

- **A visual checklist** (a to-do list to read): a title text block, then for
  each item a small rounded `shape` (the box, filled with `var(--pd-surface)`
  and bordered with `var(--pd-primary)`) next to a `text` block. Keep rows on a
  regular grid (for example boxes at x=96 and text at x=160, rows 96 px apart).
- **A "select all that apply" checklist**: a `quiz` slide with a
  `multiple-choice` question with `allowMultiple: true`, framed by the slide's
  blocks.
- Keep triggers out unless needed; if one is, it must point at a block of the
  same slide.

### Steps templates

A title text block, then N repeated groups of a number (a circle `shape` with a
text block on it, or one text block set in a big font), a heading and a line of
text, laid out on a regular grid. Use `var(--pd-accent)` for the numbers so the
colourway recolours them.

## Layouts

A **layout** is a template that says *where things go* but holds no words of
its own. When a pack with layouts is applied, SCORMCraft reads each slide's content
by role (its title, its lead paragraph, its items...) and pours it into the
pack's layout for that kind of slide. Apply another pack and the same content
is poured into that pack's layouts; apply the first again and you get exactly
the first result back. This is what makes a theme change the *layout* of a
course, not just its colours.

### What makes a template a layout

1. Its slide has **one top-level `container` named `Layout: <category>`**, at
   `0,0`, the size of the stage (`Layout: cover`, `Layout: steps`). The
   category must be the template's `category`. Decoration that sits under it
   (a big shape, a stripe) goes in the slide's `blocks` *before* it.
2. **Every `text` block in it is a slot, named by role.** A layout has no words
   of its own: the text you type in a slot is only a placeholder the author
   sees when inserting it, and is never shown in a course. SCORMCraft refuses a
   layout with an unnamed text.
3. Item parts sit **inside a container or group named `Item 1`**.

### The slots

| Name | Takes |
| --- | --- |
| `Eyebrow` | The small label above the title ("Part 2", "Module 1 · Planning"). |
| `Title` | The slide's title. |
| `Lead` | The first paragraph after the title. |
| `Extra` | Every other paragraph, one after another, each drawn like this slot. |
| `Footer` | A closing line at the end. |
| `Item 1` | A container or group: **one item, repeated for every item the slide has.** Two items, two copies; ten items, ten copies. |
| `Item 1 title`, `Item 1 body` | An item's heading and its text (several body paragraphs repeat the body slot). |
| `Item 1 mark` | An item's own short mark, if it has one (the S, T, O, P of a mnemonic). |
| `Item 1 number` | The item's number, drawn by the layout: write `1` or `01` and every item is numbered the same way. If the item has its own mark, the mark is shown here instead. |
| `Item 1 check` | A tick or symbol drawn on every item (`✓`). |
| `Button` | The slide's buttons, in order. Name a `button` block `Button`. |
| `Media` | The slide's pictures and video, in order (an `image` block named `Media`). |
| `Label` | Words that belong to the look, not the course: a map's grid coordinates, a legend's "Contour · 40 m". Drawn on every slide exactly as written, and never read as the course's content. |

Everything else in a layout is decoration: panels, cards, rules, circles,
stripes. It is copied onto every slide that uses the layout. Use theme colours
(`var(--pd-…)`) for all of it, so colourways still work.

A slot the slide has nothing for is left out, so design for a missing eyebrow
or lead. Content the layout has no slot for is never dropped: it goes after the
last slot, drawn like it. Put the item container inside a flow container
(`row`, `column` or `grid`) so any number of items lays itself out; in a
`free` container, items past the ones you drew continue the step between the
last two.

### The layouts a pack should have

One per category the course uses: `cover`, `divider`, `concept`, `steps`,
`checklist`, `quiz`, `summary`. When a pack lacks one, the nearest is used
(a `checklist` slide takes `steps`, a `divider` takes `cover`...). A quiz
layout is a `"type": "quiz"` slide with a sample `question` (the course keeps
its own question; only the frame is the layout's). Results slides use the
`summary` layout.

| Category | The slots it usually has |
| --- | --- |
| `cover` | Eyebrow, Title, Lead, Button |
| `divider` | Eyebrow (the part: "Part 2"), Title, Lead |
| `concept` | Eyebrow, Title, Lead, Extra, and an `Item 1` (title, body) for key points |
| `steps` | Eyebrow, Title, Lead, `Item 1` (number, title, body) |
| `checklist` | Eyebrow, Title, Lead, `Item 1` (check, title, body); fit 10 items, so two columns |
| `quiz` | Eyebrow, Title, Lead, in a band at the top |
| `summary` | Eyebrow, Title, Lead, `Item 1` (number, title, body), Footer, Button |

Build layouts in flow (see `docs/ai-authoring.md`): a root `column`, rows,
grids and cards with `hug` and `fill` sizes. Then they fit any amount of text,
any number of items, and reflow on phones.

### A layout, whole

```json
{
  "id": "layout-steps", "name": "Steps layout", "category": "steps",
  "description": "Numbered cards side by side.",
  "slide": {
    "id": "5b000001-0000-4000-8000-000000000001", "name": "Steps", "type": "content",
    "background": { "color": "var(--pd-ground)" },
    "blocks": [{
      "id": "container-5b000002-0000-4000-8000-000000000002", "type": "container", "name": "Layout: steps",
      "layout": "column", "gap": 14, "position": { "x": 0, "y": 0 }, "size": { "width": 1280, "height": 720 },
      "paddingSides": { "top": 52, "right": 64, "bottom": 52, "left": 64 },
      "children": [
        { "id": "text-5b000003-0000-4000-8000-000000000003", "type": "text", "name": "Title",
          "position": { "x": 0, "y": 0 }, "size": { "width": 900, "height": 56 },
          "content": { "en": "<p>Steps title</p>" }, "flow": { "width": "fill", "height": "hug" },
          "style": { "fontFamily": "var(--pd-font-heading)", "fontSize": 44, "fontWeight": "800", "color": "var(--pd-ink)" } },
        { "id": "container-5b000004-0000-4000-8000-000000000004", "type": "container", "layout": "row", "gap": 18,
          "position": { "x": 0, "y": 0 }, "size": { "width": 1150, "height": 300 }, "flow": { "width": "fill", "height": "hug" },
          "children": [
            { "id": "container-5b000005-0000-4000-8000-000000000005", "type": "container", "name": "Item 1",
              "layout": "column", "gap": 10, "position": { "x": 0, "y": 0 }, "size": { "width": 280, "height": 240 },
              "paddingSides": { "top": 24, "right": 24, "bottom": 24, "left": 24 },
              "background": { "kind": "solid", "color": "var(--pd-surface)" },
              "border": { "width": 0, "style": "solid", "color": "#000000", "radius": 24 },
              "flow": { "width": "fill", "height": "fill" },
              "children": [
                { "id": "text-5b000006-0000-4000-8000-000000000006", "type": "text", "name": "Item 1 number",
                  "position": { "x": 0, "y": 0 }, "size": { "width": 48, "height": 30 }, "content": { "en": "<p>1</p>" },
                  "flow": { "width": "fill", "height": "hug" },
                  "style": { "fontSize": 24, "fontWeight": "800", "color": "var(--pd-accent)" } },
                { "id": "text-5b000007-0000-4000-8000-000000000007", "type": "text", "name": "Item 1 title",
                  "position": { "x": 0, "y": 0 }, "size": { "width": 230, "height": 28 }, "content": { "en": "<p>Step title</p>" },
                  "flow": { "width": "fill", "height": "hug" },
                  "style": { "fontFamily": "var(--pd-font-heading)", "fontSize": 20, "fontWeight": "800", "color": "var(--pd-ink)" } },
                { "id": "text-5b000008-0000-4000-8000-000000000008", "type": "text", "name": "Item 1 body",
                  "position": { "x": 0, "y": 0 }, "size": { "width": 230, "height": 48 }, "content": { "en": "<p>What to do.</p>" },
                  "flow": { "width": "fill", "height": "hug" },
                  "style": { "fontSize": 15, "color": "var(--pd-body)", "lineHeight": 1.55 } }
              ] }
          ] }
      ]
    }]
  }
}
```

The built-in packs' layouts are made by `crates/theme-packs/tools/layouts.py`;
read it for two complete sets that look nothing alike (Trail Guide and Soft
Modern).

### Writing a course for layouts

A course made to be themed names its texts by role too: put each slide's
content in one container named `Layout: <category>` and name the texts
`Eyebrow`, `Title`, `Lead`, `Extra`, `Item 1 title`, `Item 1 body`... with no
positions, colours or fonts that matter. Apply a pack and it is drawn. A slide
not written that way is read by look (its largest text is the title, bold
texts start items), so older courses take layouts too.

From the command line, `scormcraft theme course.json pack/theme.json -o out.json`
applies a pack to a course file exactly as the studio does.

## Limits

- Zip: at most 600 entries, 20 MB per file, 64 MB in total once unpacked;
  the upload limit of the server (100 MB by default) applies to the zip.
- 24 colourways; 64 palette colours; 16 fonts; 100 templates; 100 components.
- A component, and a template's slide with its components drawn: up to 5,000
  objects.
- A slide: up to 500 blocks, 50 layers.
- Colour strings are at most 42 characters.

## Making and checking a pack

1. **Start from the starter.** Copy `docs/themes/starter/` to a folder of your
   own. Change `id` and `name` first, so the pack doesn't replace someone
   else's.
2. **Edit `theme.json`.** Keep the `$schema` line. Editors that read JSON
   Schema (VS Code, JetBrains, Zed) will then complete keys and mark mistakes
   as you type. The schema covers the pack's own fields exactly. For the
   slides inside templates it checks the outline and the colour rule, not
   every block's fields.
3. **Check it** with SCORMCraft's command-line tool:

   ```
   scormcraft theme check my-pack/            a folder
   scormcraft theme check My.scormcrafttheme      or a finished file
   ```

   This runs exactly the checks of **Import theme**, slides included. It
   prints `ok` and what the pack holds, or `FAIL` and every problem with its
   path, then exits 0 or 1, so it also works in a build script. It also notes
   layouts that are missing and fonts or pictures that nothing uses.
4. **Pack it**: `scormcraft theme pack my-pack/ [-o My.scormcrafttheme]` zips
   `theme.json`, `fonts/` and `media/` correctly, and writes nothing if the
   pack wouldn't import. Without `-o`, the file is
   `<id>-<version>.scormcrafttheme`.
5. **Try it**: import it at **Courses > Import theme**, apply it to a course,
   flip through the colourways and insert every template.
   `scormcraft theme course.json my-pack/theme.json -o out.json` applies it to a
   course file without the studio.

The checker is built from the SCORMCraft repo: `cargo build -p scormcraft-cli`, then
use `target/debug/scormcraft`.

Only the version check is left for the import itself. A pack whose `id` is
already installed must have a higher `version`; the checker can't know what an
organisation has installed.

## Versions of the format

`scormcraftThemePack` is the version of this format. This document describes
format **1**.

- Within format 1, changes only add things: new optional fields, new
  template categories, new block types and styles in slides. A field's name
  and meaning never change, and a pack that imports today keeps importing
  into every later SCORMCraft.
- A newer pack may use something an older SCORMCraft doesn't know yet, such as a
  new block type in a template. The older SCORMCraft refuses it and names the
  path, just as it would any other mistake.
- Anything an older reader would misread (a renamed field, a changed meaning,
  a new required field) is format **2**. SCORMCraft will say which formats it
  reads, and keep reading format 1.
- Unknown keys stay errors in every format. A misspelt key is caught, never
  silently dropped. `$schema` is the one exception.

The slides inside templates are SCORMCraft course JSON, which has its own version
and the same promise (decision 0001). The rules for packs are in decision 0005.

## Common errors

| Message | Cause |
| --- | --- |
| `the zip has no theme.json at its top level` | `theme.json` is inside a folder in the zip. Zip the folder's *contents*. |
| `media/x.png is used but isn't in the zip` | A path in `theme.json` has no file (or a different name/case). |
| `/templates/0/slide: ... color ...` | A colour that isn't allowed: a name like `red`, `var(--pd-x, red)`, or `var(--other)`. |
| `/templates/1/slide/triggers/...` | A trigger refers to a block, layer or slide that isn't in the same slide. |
| `/templates/3/slide/question/choices: at least one choice must be correct` | A quiz question needs a correct answer. |
| `unknown field "temlpates"` | A misspelt key at the top level, in a colourway or in a template. |
| `this version of the pack, or a newer one, is already installed` | Raise `version` and import again. |
| `must be "uploaded"` / `must be a font file inside the pack` | A font entry takes its file from a website. Bring the file instead. |
| `doesn't look like its file type` | The file's contents aren't the type its extension says. |
