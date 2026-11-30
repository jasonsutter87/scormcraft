# Building SCORMCraft slides as an AI

SCORMCraft slides are JSON. This guide is for a model that writes that JSON. Follow
it and the slides validate, render the same in the studio, the player and an
LMS export, and a person can still open them in the studio and edit them.

The whole course format is also a JSON Schema,
[`schema/course.schema.json`](../schema/course.schema.json), made from SCORMCraft's
own types. Check a course against it before importing: it catches wrong field
names, types and values. SCORMCraft's import still checks what a schema can't, such
as ids that must point at something.

## The rule: lay out with flow, not coordinates

SCORMCraft has two ways to place a block:

- **Flow.** A `container` block with `layout` of `row`, `column` or `grid`
  arranges its children, the way CSS flexbox and grid do. You say how big each
  child is (fixed, hug its contents, or fill the space) and the browser does the
  rest. You never compute an x or y.
- **Absolute.** A block on the slide itself, or in a container whose `layout` is
  `free`, sits at its `position` and `size`.

**Prefer flow for everything that carries content.** Use absolute placement only
for decoration and deliberate overlaps: a background blob, a corner shape, a
badge sitting on top of a photo. A slide built this way survives edits (change a
sentence and the card grows), other stage sizes, and a person nudging one block
in the studio.

The usual shape of a slide is one root `column` at `0,0` the size of the stage
(1280 x 720 unless the course says otherwise), holding rows, columns and grids,
which hold the actual text, images and buttons. Decoration goes in the slide's
`blocks` list before the root, so it paints underneath.

## A slide

```jsonc
{
  "id": "<uuid>", "name": "Concept", "type": "content",
  "background": { "color": "#F7F6FB" },
  "blocks": [ /* decoration first, then the root column */ ]
}
```

Every block needs, whatever it is:

| Field | Value |
| --- | --- |
| `id` | A fresh UUID, optionally prefixed by its kind: `text-0b8f...`. Unique in the course. |
| `type` | `text`, `image`, `shape`, `button`, `container`, ... |
| `position` | `{ "x": 0, "y": 0 }`. Required, but **ignored inside a flow container**. Write zeros. |
| `size` | `{ "width": 300, "height": 40 }`, both above zero. Inside a flow container it is the **fallback fixed size** (see below), so give a sensible one. |

Text is `{ "type": "text", "content": { "en": "<p>Hello</p>" }, "style": { "fontSize": 20, "fontWeight": "700", "color": "#1C1B29" } }`.
`content` is HTML (`p`, `strong`, `em`, `ul`, `li`, `a`; scripts are stripped) in
a map from locale to text. Put the paragraph in `<p>` and set the size in
`style.fontSize`, not with a heading tag. `fontWeight` is a string such as `"400"`
or `"700"`.

## Containers

```jsonc
{ "type": "container", "layout": "row", "gap": 20, "align": "center", "justify": "space-between",
  "padding": 16, "children": [ /* blocks */ ] }
```

| Field | Values | Notes |
| --- | --- | --- |
| `layout` | `"row"`, `"column"`, `"grid"`, `"free"` | `free` (the default) is the old absolute container. |
| `gap` | number, 0 to 200 | Space between children. In a grid it is the gap for both directions. |
| `rowGap`, `columnGap` | number, 0 to 200 | Grid only; each overrides `gap` for its direction. |
| `padding` | number, 0 to 500 | Space inside the edges, all four sides. |
| `paddingSides` | `{ "top": 8, "right": 16, "bottom": 8, "left": 16 }` | Per side. Wins over `padding`. Write all four. |
| `align` | `"start"` `"center"` `"end"` `"stretch"` `"baseline"` | Cross axis: top to bottom in a row, left to right in a column. Default `start` (a grid stretches). |
| `justify` | `"start"` `"center"` `"end"` `"space-between"` `"space-around"` `"space-evenly"` | Main axis: left to right in a row, top to bottom in a column. Default `start`. |
| `wrap` | `true` / `false` | Row or column only. Children flow onto a new line instead of overflowing. |
| `columns` | `[ {"fr": 1}, {"px": 240}, "auto" ]` | Grid only, 1 to 24 tracks. `{"fr": n}` is a share of the free width, `{"px": n}` a fixed width, `"auto"` as wide as its content. |
| `clipContent` | `true` / `false` | Hide whatever sticks out of the box (CSS `overflow: hidden`). Needed for rounded progress bars. |

A container is also a box you can paint, with the same fields every block has:
`background` (`{ "kind": "solid", "color": "#FFFFFF" }` or a gradient), `fill`
(a plain colour), `border` (`{ "width": 1, "color": "#E6E4EF", "radius": 24 }`),
`shadow` (`{ "offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.1)" }`),
`opacity`, `clip` (a clip-path mask such as `{ "kind": "preset", "shape": "circle" }`)
and `rotation`.
That is how a card is made: a `column` with padding, a white `background`, a
`border.radius` and a `shadow`.

A grid also accepts the older `cols` (a count of equal 12ths) and `gutter`.
Don't use them in new slides; use `columns` and `gap`.

Containers nest to 8 levels. Real slides need about 4: root, section, card, row.

## Sizing a child: `flow`

Every child of a flow container takes a `flow` object. All its fields are
optional, but **always set `width` and `height` yourself**, so the layout never
depends on a default.

```jsonc
"flow": { "width": "fill", "height": { "fixed": 240 }, "minWidth": 120, "maxWidth": 640,
          "grow": 1, "alignSelf": "center", "rowSpan": 2 }
```

`width` and `height` each take one of three values:

| Value | Means | CSS it becomes |
| --- | --- | --- |
| `{ "fixed": 240 }` | Exactly 240 px. | `width: 240px` (and `flex-shrink: 0` along the main axis) |
| `"hug"` | As big as the contents. Text wraps once it reaches the container's edge. | `width: fit-content` |
| `"fill"` | Take the space that is left. Along the container's main axis it shares the leftover with other `fill` siblings equally. Across the main axis it stretches to the full width or height. In a grid it fills its cell. | main axis: `flex: 1 1 0; min-width: 0`. Cross axis: `align-self: stretch` |

"Main axis" is horizontal in a `row` and vertical in a `column`. So in a row,
`width: "fill"` splits the leftover width and `height: "fill"` stretches to the
row's height. In a column it is the other way round.

The other fields:

| Field | Means | CSS |
| --- | --- | --- |
| `minWidth`, `maxWidth`, `minHeight`, `maxHeight` | Limits in px, up to 10000. | `min-width` and so on |
| `grow` | Weighted share of leftover space along the main axis, 0 to 100. Overrides what `fill` implies. Use it with `hug` or `fixed` widths to make one child soak up the slack. | `flex-grow` |
| `alignSelf` | `start` `center` `end` `stretch` `baseline`: this child's own cross-axis alignment. Ignored if the child fills the cross axis. | `align-self` |
| `rowSpan` | Grid rows to cover, 1 to 24. | `grid-row: span n` |

The block's own `colSpan` (next to `type` and `size`, not inside `flow`) is the
number of grid columns to cover. With `columns` set, the default is 1.

If you leave `width` or `height` out, the child uses its `size` as a fixed
size. In a grid an omitted `width` is `fill`. Don't rely on this.

### What decides the size, in order

1. `fixed` is exact, whatever else is going on.
2. `fill` shares the space left after every `fixed` and `hug` sibling and the
   gaps and padding. That needs a container with a definite size on that axis:
   a `fixed` size, or `fill` inside a parent that has one. The root column has
   one (the stage). A `fill` height inside a `hug` height container collapses to
   nothing, so give the chain down from the root explicit sizes.
3. `hug` measures the contents.
4. `min*`/`max*` clamp the result.

### Grids

A grid has columns and as many rows as the children need. Each row is as tall
as its tallest child. There is no row template; to make rows equal, give the
cards the same fixed `height`, or set `height: "fill"` on a grid that has a
definite height and let one row fill it. Children are placed left to right, top
to bottom in the order they are listed.

## Recipes

- **Centre something**: a `column` or `row` with `align: "center"` and
  `justify: "center"`, and the child `hug`.
- **Header left, controls right**: a `row` with `justify: "space-between"`,
  `align: "center"` and two `hug` children (each usually a row of its own).
- **Fixed sidebar, flexible main**: a `row`; the sidebar `{ "fixed": 320 }`,
  the main area `"fill"`.
- **Equal columns**: a `row` whose children are all `width: "fill"`, or a
  `grid` with `columns` of `{"fr": 1}`.
- **Push one item to the far end**: give the item before it `grow: 1`, or use
  `space-between`.
- **A circle badge with a number**: a `row` of fixed 52 x 52, `align` and
  `justify` `center`, a `border.radius` of 26, and one text child.
- **A progress bar**: a fixed-size `row` with a track `background`,
  `clipContent: true`, and one inner container whose width is the progress.
- **Decoration**: put a block with a real `position` in the slide's `blocks`
  before the root, and mark it `"a11y": { "decorative": true }`.
- **Interaction**: triggers, states, timelines and animations address a block by
  `id`, and work the same inside a container. A block's `startSec` and
  `durationSec` hide and show it in place. Prefer relative motion paths
  (`relative: true`, the default): an absolute path starts from a position that
  flow ignores.

## Example: two-column concept slide

A title, then a row: text on the left (`fill`), a fixed-width card on the right.

```json slide
{
  "id": "0000000b-0000-4000-8000-000000000000", "name": "Concept", "type": "content",
  "background": {"color": "#F7F6FB"},
  "blocks": [
    {
      "id": "container-0000000a-0000-4000-8000-000000000000", "type": "container",
      "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1280, "height": 720},
      "padding": 0, "paddingSides": {"top": 40, "right": 64, "bottom": 40, "left": 64}, "gap": 28,
      "children": [
        {
          "id": "text-00000001-0000-4000-8000-000000000000", "type": "text",
          "position": {"x": 0, "y": 0}, "size": {"width": 800, "height": 60},
          "content": {"en": "<p>Why a budget works</p>"},
          "style": {"fontSize": 46, "color": "#1C1B29", "fontWeight": "800"},
          "flow": {"width": "fill", "height": "hug"}
        },
        {
          "id": "container-00000009-0000-4000-8000-000000000000", "type": "container",
          "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 1100, "height": 400},
          "gap": 48, "align": "stretch", "flow": {"width": "fill", "height": "fill"},
          "children": [
            {
              "id": "container-00000005-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 400, "height": 300}, "gap": 14,
              "flow": {"width": "fill", "height": "fill"},
              "children": [
                {
                  "id": "text-00000002-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": 40},
                  "content": {"en": "<p>Give every dollar a job</p>"},
                  "style": {"fontSize": 28, "color": "#1C1B29", "fontWeight": "700"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000003-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": 100},
                  "style": {"fontSize": 20, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"},
                  "content": {
                    "en": "<p>A budget is a plan for your money before the month starts. People who plan spend less on things they forget about.</p>"
                  }
                },
                {
                  "id": "text-00000004-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": 60},
                  "content": {"en": "<p>Start with what comes in, then what must go out.</p>"},
                  "style": {"fontSize": 20, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000008-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 460, "height": 300}, "gap": 16,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": {"fixed": 460}, "height": "fill"},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "shape-00000006-0000-4000-8000-000000000000", "type": "shape",
                  "shape": "rectangle", "position": {"x": 0, "y": 0},
                  "size": {"width": 400, "height": 240}, "fill": "#E7E0FF",
                  "border": {"width": 0, "radius": 16},
                  "flow": {"width": "fill", "height": {"fixed": 240}}
                },
                {
                  "id": "text-00000007-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": 60},
                  "content": {"en": "<p>Income minus fixed costs leaves what you can plan.</p>"},
                  "style": {"fontSize": 18, "color": "#1C1B29", "fontWeight": "600"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            }
          ]
        }
      ]
    }
  ]
}
```

## Example: a four-step row

Four cards that share the width equally and stretch to the same height. Each
card is a column: a numbered badge, a title and a sentence.

```json slide
{
  "id": "00000023-0000-4000-8000-000000000000", "name": "Steps", "type": "content",
  "background": {"color": "#F7F6FB"},
  "blocks": [
    {
      "id": "container-00000022-0000-4000-8000-000000000000", "type": "container",
      "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1280, "height": 720},
      "padding": 0, "paddingSides": {"top": 40, "right": 64, "bottom": 40, "left": 64}, "gap": 28,
      "children": [
        {
          "id": "text-0000000c-0000-4000-8000-000000000000", "type": "text",
          "position": {"x": 0, "y": 0}, "size": {"width": 900, "height": 60},
          "content": {"en": "<p>Build a monthly budget in 4 steps</p>"},
          "style": {"fontSize": 46, "color": "#1C1B29", "fontWeight": "800"},
          "flow": {"width": "fill", "height": "hug"}
        },
        {
          "id": "container-00000021-0000-4000-8000-000000000000", "type": "container",
          "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 1100, "height": 400},
          "gap": 20, "align": "stretch", "flow": {"width": "fill", "height": "fill"},
          "children": [
            {
              "id": "container-00000011-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 250, "height": 300}, "gap": 12,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24}, "flow": {"width": "fill", "height": "fill"},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "container-0000000e-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 52, "height": 52},
                  "align": "center", "justify": "center",
                  "background": {"kind": "solid", "color": "#7C5CFF"},
                  "border": {"width": 0, "radius": 26},
                  "flow": {"width": {"fixed": 52}, "height": {"fixed": 52}},
                  "children": [
                    {
                      "id": "text-0000000d-0000-4000-8000-000000000000", "type": "text",
                      "position": {"x": 0, "y": 0}, "size": {"width": 20, "height": 30},
                      "content": {"en": "<p>1</p>"},
                      "style": {"fontSize": 22, "color": "#FFFFFF", "fontWeight": "800"},
                      "flow": {"width": "hug", "height": "hug"}
                    }
                  ]
                },
                {
                  "id": "text-0000000f-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 30},
                  "content": {"en": "<p>List income</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000010-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 80},
                  "content": {"en": "<p>Add up everything that arrives each month.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000016-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 250, "height": 300}, "gap": 12,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24}, "flow": {"width": "fill", "height": "fill"},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "container-00000013-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 52, "height": 52},
                  "align": "center", "justify": "center",
                  "background": {"kind": "solid", "color": "#7C5CFF"},
                  "border": {"width": 0, "radius": 26},
                  "flow": {"width": {"fixed": 52}, "height": {"fixed": 52}},
                  "children": [
                    {
                      "id": "text-00000012-0000-4000-8000-000000000000", "type": "text",
                      "position": {"x": 0, "y": 0}, "size": {"width": 20, "height": 30},
                      "content": {"en": "<p>2</p>"},
                      "style": {"fontSize": 22, "color": "#FFFFFF", "fontWeight": "800"},
                      "flow": {"width": "hug", "height": "hug"}
                    }
                  ]
                },
                {
                  "id": "text-00000014-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 30},
                  "content": {"en": "<p>List must-pays</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000015-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 80},
                  "content": {"en": "<p>Rent, bills, transport, debt payments.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-0000001b-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 250, "height": 300}, "gap": 12,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24}, "flow": {"width": "fill", "height": "fill"},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "container-00000018-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 52, "height": 52},
                  "align": "center", "justify": "center",
                  "background": {"kind": "solid", "color": "#7C5CFF"},
                  "border": {"width": 0, "radius": 26},
                  "flow": {"width": {"fixed": 52}, "height": {"fixed": 52}},
                  "children": [
                    {
                      "id": "text-00000017-0000-4000-8000-000000000000", "type": "text",
                      "position": {"x": 0, "y": 0}, "size": {"width": 20, "height": 30},
                      "content": {"en": "<p>3</p>"},
                      "style": {"fontSize": 22, "color": "#FFFFFF", "fontWeight": "800"},
                      "flow": {"width": "hug", "height": "hug"}
                    }
                  ]
                },
                {
                  "id": "text-00000019-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 30},
                  "content": {"en": "<p>Plan the rest</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-0000001a-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 80},
                  "content": {"en": "<p>Split what is left between needs, goals and fun.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000020-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 250, "height": 300}, "gap": 12,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24}, "flow": {"width": "fill", "height": "fill"},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "container-0000001d-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 52, "height": 52},
                  "align": "center", "justify": "center",
                  "background": {"kind": "solid", "color": "#7C5CFF"},
                  "border": {"width": 0, "radius": 26},
                  "flow": {"width": {"fixed": 52}, "height": {"fixed": 52}},
                  "children": [
                    {
                      "id": "text-0000001c-0000-4000-8000-000000000000", "type": "text",
                      "position": {"x": 0, "y": 0}, "size": {"width": 20, "height": 30},
                      "content": {"en": "<p>4</p>"},
                      "style": {"fontSize": 22, "color": "#FFFFFF", "fontWeight": "800"},
                      "flow": {"width": "hug", "height": "hug"}
                    }
                  ]
                },
                {
                  "id": "text-0000001e-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 30},
                  "content": {"en": "<p>Check weekly</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-0000001f-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 200, "height": 80},
                  "content": {"en": "<p>Compare plan and spending, then adjust.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            }
          ]
        }
      ]
    }
  ]
}
```

## Example: a 2 x 3 card grid

Three equal columns, six cards. The grid fills the room under the title and
each card is `fill` wide and `200` tall.

```json slide
{
  "id": "00000039-0000-4000-8000-000000000000", "name": "Cards", "type": "content",
  "background": {"color": "#F7F6FB"},
  "blocks": [
    {
      "id": "container-00000038-0000-4000-8000-000000000000", "type": "container",
      "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1280, "height": 720},
      "padding": 0, "paddingSides": {"top": 40, "right": 64, "bottom": 40, "left": 64}, "gap": 28,
      "children": [
        {
          "id": "text-00000024-0000-4000-8000-000000000000", "type": "text",
          "position": {"x": 0, "y": 0}, "size": {"width": 700, "height": 60},
          "content": {"en": "<p>Six ways to save</p>"},
          "style": {"fontSize": 46, "color": "#1C1B29", "fontWeight": "800"},
          "flow": {"width": "fill", "height": "hug"}
        },
        {
          "id": "container-00000037-0000-4000-8000-000000000000", "type": "container",
          "layout": "grid", "position": {"x": 0, "y": 0}, "size": {"width": 1100, "height": 400},
          "columns": [{"fr": 1}, {"fr": 1}, {"fr": 1}], "rowGap": 20, "columnGap": 20,
          "flow": {"width": "fill", "height": "fill"},
          "children": [
            {
              "id": "container-00000027-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-00000025-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Cook at home</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000026-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Meals cost a third of takeaway.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-0000002a-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-00000028-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Cancel unused plans</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000029-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Check subscriptions every quarter.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-0000002d-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-0000002b-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Wait 48 hours</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-0000002c-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Let a big purchase cool off.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000030-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-0000002e-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Pay yourself first</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-0000002f-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Move savings out on payday.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000033-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-00000031-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Compare prices</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000032-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Two minutes can save twenty dollars.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000036-0000-4000-8000-000000000000", "type": "container",
              "layout": "column", "position": {"x": 0, "y": 0},
              "size": {"width": 300, "height": 200}, "gap": 8,
              "paddingSides": {"top": 24, "right": 24, "bottom": 24, "left": 24},
              "background": {"kind": "solid", "color": "#FFFFFF"},
              "border": {"width": 0, "radius": 24},
              "flow": {"width": "fill", "height": {"fixed": 200}},
              "shadow": {"offsetX": 0, "offsetY": 8, "blur": 24, "color": "rgba(28,27,41,0.10)"},
              "children": [
                {
                  "id": "text-00000034-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 30},
                  "content": {"en": "<p>Track small spends</p>"},
                  "style": {"fontSize": 22, "color": "#1C1B29", "fontWeight": "800"},
                  "flow": {"width": "fill", "height": "hug"}
                },
                {
                  "id": "text-00000035-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 300, "height": 60},
                  "content": {"en": "<p>Coffee adds up faster than rent.</p>"},
                  "style": {"fontSize": 17, "color": "#4A4860"},
                  "flow": {"width": "fill", "height": "hug"}
                }
              ]
            }
          ]
        }
      ]
    }
  ]
}
```

## Example: nested header and footer

The header is a row with two groups pushed apart; the progress bar is a clipped
track holding a bar. The footer puts a button at the far end. The middle
section is a column that fills what is left and centres its text.

```json slide
{
  "id": "0000004a-0000-4000-8000-000000000000", "name": "Header and footer", "type": "content",
  "background": {"color": "#F7F6FB"},
  "blocks": [
    {
      "id": "container-00000049-0000-4000-8000-000000000000", "type": "container",
      "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1280, "height": 720},
      "padding": 0, "paddingSides": {"top": 40, "right": 64, "bottom": 40, "left": 64}, "gap": 24,
      "children": [
        {
          "id": "container-00000042-0000-4000-8000-000000000000", "type": "container",
          "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 1152, "height": 36},
          "justify": "space-between", "align": "center", "flow": {"width": "fill", "height": "hug"},
          "children": [
            {
              "id": "container-0000003f-0000-4000-8000-000000000000", "type": "container",
              "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 400, "height": 36},
              "gap": 12, "align": "center", "flow": {"width": "hug", "height": "hug"},
              "children": [
                {
                  "id": "container-0000003d-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0},
                  "size": {"width": 120, "height": 36}, "align": "center",
                  "paddingSides": {"top": 0, "right": 16, "bottom": 0, "left": 16},
                  "background": {"kind": "solid", "color": "#E7E0FF"},
                  "border": {"width": 0, "radius": 18},
                  "flow": {"width": "hug", "height": {"fixed": 36}},
                  "children": [
                    {
                      "id": "text-0000003c-0000-4000-8000-000000000000", "type": "text",
                      "position": {"x": 0, "y": 0}, "size": {"width": 100, "height": 24},
                      "content": {"en": "<p>Life Skills</p>"},
                      "style": {"fontSize": 15, "color": "#1C1B29", "fontWeight": "600"},
                      "flow": {"width": "hug", "height": "hug"}
                    }
                  ]
                },
                {
                  "id": "text-0000003e-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 260, "height": 24},
                  "content": {"en": "<p>Module 1 - Money basics</p>"},
                  "style": {"fontSize": 15, "color": "#4A4860", "fontWeight": "600"},
                  "flow": {"width": "hug", "height": "hug"}
                }
              ]
            },
            {
              "id": "container-00000041-0000-4000-8000-000000000000", "type": "container",
              "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 240, "height": 22},
              "gap": 12, "align": "center", "flow": {"width": "hug", "height": "hug"},
              "children": [
                {
                  "id": "container-0000003b-0000-4000-8000-000000000000", "type": "container",
                  "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 160, "height": 8},
                  "clipContent": true, "background": {"kind": "solid", "color": "#E6E4EF"},
                  "border": {"width": 0, "radius": 4},
                  "flow": {"width": {"fixed": 160}, "height": {"fixed": 8}},
                  "children": [
                    {
                      "id": "container-0000003a-0000-4000-8000-000000000000", "type": "container",
                      "layout": "row", "position": {"x": 0, "y": 0},
                      "size": {"width": 48, "height": 8},
                      "background": {"kind": "solid", "color": "#7C5CFF"},
                      "flow": {"width": {"fixed": 48}, "height": "fill"},
                      "children": []
                    }
                  ]
                },
                {
                  "id": "text-00000040-0000-4000-8000-000000000000", "type": "text",
                  "position": {"x": 0, "y": 0}, "size": {"width": 60, "height": 22},
                  "content": {"en": "<p>3 of 10</p>"},
                  "style": {"fontSize": 14, "color": "#4A4860", "fontWeight": "600"},
                  "flow": {"width": "hug", "height": "hug"}
                }
              ]
            }
          ]
        },
        {
          "id": "container-00000048-0000-4000-8000-000000000000", "type": "container",
          "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1152, "height": 400},
          "gap": 14, "justify": "center", "flow": {"width": "fill", "height": "fill"},
          "children": [
            {
              "id": "text-00000046-0000-4000-8000-000000000000", "type": "text",
              "position": {"x": 0, "y": 0}, "size": {"width": 900, "height": 60},
              "content": {"en": "<p>Where does your money go?</p>"},
              "style": {"fontSize": 46, "color": "#1C1B29", "fontWeight": "800"},
              "flow": {"width": "fill", "height": "hug"}
            },
            {
              "id": "text-00000047-0000-4000-8000-000000000000", "type": "text",
              "position": {"x": 0, "y": 0}, "size": {"width": 900, "height": 60},
              "style": {"fontSize": 22, "color": "#4A4860"},
              "flow": {"width": "fill", "height": "hug"},
              "content": {
                "en": "<p>Most people can name their rent but not their spending on small things.</p>"
              }
            }
          ]
        },
        {
          "id": "container-00000045-0000-4000-8000-000000000000", "type": "container",
          "layout": "row", "position": {"x": 0, "y": 0}, "size": {"width": 1152, "height": 48},
          "justify": "space-between", "align": "center", "flow": {"width": "fill", "height": "hug"},
          "children": [
            {
              "id": "text-00000043-0000-4000-8000-000000000000", "type": "text",
              "position": {"x": 0, "y": 0}, "size": {"width": 360, "height": 24},
              "content": {"en": "<p>Press Next when you are ready.</p>"},
              "style": {"fontSize": 16, "color": "#4A4860"},
              "flow": {"width": "hug", "height": "hug"}
            },
            {
              "id": "button-00000044-0000-4000-8000-000000000000", "type": "button",
              "label": {"en": "Next"}, "position": {"x": 0, "y": 0},
              "size": {"width": 140, "height": 48}, "action": {"type": "nextSlide"},
              "fill": "#7C5CFF", "border": {"width": 0, "radius": 24},
              "flow": {"width": {"fixed": 140}, "height": {"fixed": 48}}
            }
          ]
        }
      ]
    }
  ]
}
```

A button on its own, as it appears in that footer:

```json block
{
  "id": "button-00000044-0000-4000-8000-000000000000", "type": "button", "label": {"en": "Next"},
  "position": {"x": 0, "y": 0}, "size": {"width": 140, "height": 48},
  "action": {"type": "nextSlide"}, "fill": "#7C5CFF", "border": {"width": 0, "radius": 24},
  "flow": {"width": {"fixed": 140}, "height": {"fixed": 48}}
}
```

## Example: decoration under a flow layout

The circle is placed by `position`, partly off the stage, and comes first so it
paints under the root. The root has no background, so the circle shows through.

```json slide
{
  "id": "0000004e-0000-4000-8000-000000000000", "name": "Decoration", "type": "content",
  "background": {"color": "#F7F6FB"},
  "blocks": [
    {
      "id": "shape-0000004b-0000-4000-8000-000000000000", "type": "shape", "shape": "circle",
      "position": {"x": 900, "y": -160}, "size": {"width": 520, "height": 520}, "fill": "#E7E0FF",
      "name": "Decoration", "a11y": {"decorative": true}
    },
    {
      "id": "container-0000004d-0000-4000-8000-000000000000", "type": "container",
      "layout": "column", "position": {"x": 0, "y": 0}, "size": {"width": 1280, "height": 720},
      "padding": 0, "paddingSides": {"top": 40, "right": 64, "bottom": 40, "left": 64}, "gap": 28,
      "children": [
        {
          "id": "text-0000004c-0000-4000-8000-000000000000", "type": "text",
          "position": {"x": 0, "y": 0}, "size": {"width": 900, "height": 60},
          "content": {"en": "<p>Absolute blocks sit under the flow root</p>"},
          "style": {"fontSize": 40, "color": "#1C1B29", "fontWeight": "800"},
          "flow": {"width": "fill", "height": "hug"}
        }
      ]
    }
  ]
}
```

## Colours

Colours are `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb()`/`rgba()`, `hsl()`/`hsla()`,
`transparent` or `currentColor`. Named colours such as `red` are not accepted. Once theme colour references land they may also be written
as `var(--pd-<key>)`, for example `var(--pd-primary)`, so a slide follows the
course's theme instead of fixing a colour. Until that is live, write hex
colours. Use the same few colours throughout a slide, and keep text readable
against what is behind it (at least 4.5 : 1).

## Limits (validation fails past these)

- `gap`, `rowGap`, `columnGap`: 0 to 200. `padding`, `paddingSides`: 0 to 500.
- `columns`: 1 to 24 tracks; `fr` 0.1 to 100; `px` 1 to 10000.
- `flow.fixed`: 1 to 10000. `min*`/`max*`: 0 to 10000, min not above max. `grow`: 0 to 100. `rowSpan`, `colSpan`: 1 to 24.
- Containers nest to 8 levels.
- Every number is finite; every `id` unique in the course.
- Values are typed. `"align": "flex-start"` or `"width": "calc(100% - 8px)"` do
  not decode. Use the words in the tables above.

## Mistakes to avoid

1. Computing `position` for children of a row, column or grid. It is ignored.
2. Leaving `flow` off, so every child silently becomes a fixed box.
3. `fill` along an axis whose container has no definite size.
4. Long text with `hug` width inside a `row`: it can claim the whole row.
   Give paragraphs `width: "fill"` or a `maxWidth`.
5. Wide fixed children in a row with `wrap` off: they overflow the stage.
   Add up the widths, gaps and padding.
6. Setting `rotation` on flow children for layout. Rotation is a visual
   transform: it doesn't change the space the block takes.
7. Using a `group` for layout. A `group` positions children absolutely; use a
   `container`.
