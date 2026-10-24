# 0002: Flow layout for slides

Status: accepted. Recorded 2026-10-24. Format version 1.2.0.

## Context

Slide blocks were absolutely positioned. Most slides are now written by AI,
which lays content out the way HTML and CSS do (nested rows, columns and grids
with gap, padding, alignment and hug/fill sizing) and cannot compute pixel
positions reliably. The `container` block already existed, with a `free` layout
and a 12-column `grid`.

## Decision

Everything is additive and optional, under the rules of 0001.

1. `container.layout` gains `row` and `column` (CSS flex) next to `grid` and
   `free`. A container whose layout is not `free` is a *flow container*.
2. A flow container takes `gap`, `rowGap`, `columnGap`, `paddingSides`, `align`,
   `justify`, `wrap`, `columns` (a list of `{"fr": n}`, `{"px": n}` or `"auto"`)
   and `clipContent`. Its surface (background, border, radius, shadow, clip-path)
   is the block's own existing fields; nothing is duplicated. The container's
   `clipContent` is not called `clip` because the block already has a `clip`
   (a clip-path mask), and the two share a JSON object.
3. A block gets an optional `flow` object (`width`, `height` as `{"fixed": n}`,
   `"hug"` or `"fill"`, `min*`/`max*`, `grow`, `alignSelf`, `rowSpan`), read only
   when its parent is a flow container. `colSpan` already existed. In flow a
   block's `position` is ignored and `size` is the fallback fixed size.
4. All values are typed enums and numbers with ranges checked in `Validate`.
   There are no CSS strings, because the renderer writes these into `style`.
5. A fully flow slide is one root container at `0,0` the size of the stage.
   `LayoutMode` is unchanged: it would only have named the same thing.
6. `MAX_GROUP_DEPTH` goes from 5 to 8. Raising a limit never invalidates a
   stored document; older builds reject deeper ones.
7. A grid without `columns` keeps its old meaning (`cols` equal tracks, each
   child spanning the whole row unless `colSpan` says otherwise). With `columns`,
   a child spans one track by default. Grid children now render as full blocks
   (animations, states, selection), where before they were bare content.

## Consequences

- Older documents decode and write back unchanged; old builds reject documents
  that use `row` or `column` (unknown variant), per 0001.
- The studio can't know where a flow child is from the document. It reads the
  rendered boxes from the DOM, so hit areas and frames come from measurement.
- Motion paths with absolute coordinates start from a position flow ignores;
  authors use relative paths for blocks in flow.
- `docs/ai-authoring.md` is the contract for AI authors, and its examples are
  validated by `crates/core/tests/ai_authoring.rs`.
