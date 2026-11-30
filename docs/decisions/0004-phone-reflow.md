# 0004: Flow slides reflow on a phone

Status: accepted. Recorded 2026-10-24.

## Context

A slide is drawn on a fixed 16:9 stage and scaled to fit the screen. On a phone
held upright that leaves a small strip of slide with empty space above and
below, and text too small to read. Learners expect a course on a phone to read
like a web page: one column, full width, scrolling. Flow layout (decision 0003)
already lays slides out with CSS flexbox and grid, so a flow slide can follow
a narrower width the way a responsive web page does.

The course format already has per-breakpoint `overrides` on slides and blocks,
but nothing renders them, and filling them in by hand for every slide is the
work this decision avoids.

## Decision

Nothing in the course format changes. This is how the player draws a slide.

1. **Which slides reflow.** A slide reflows when it has a *flow root*: a flow
   container (`row`, `column` or `grid`) at the stage's top-left corner
   (`scormcraft_render::flow::reflows`). Other slides keep the stage's shape.
2. **When.** In the player's phone layout (below `theme.player.phone.breakpoint`)
   with the slide area taller than it is wide.
3. **How it is laid out.** The page is laid out 480 stage pixels wide and
   scaled to the screen's width, so type designed for the stage stays legible.
   It is at least as tall as the screen, grows with its content, and scrolls.
   - The flow root fills the width and grows.
   - A `row` that doesn't `wrap` stacks into a column; a row that wraps keeps
     its items side by side, so a line of chips or an icon beside its text
     stays together.
   - A `grid` becomes one column; `colSpan` and `columns` are ignored.
   - A child that fills takes the full width; a fixed width is kept but never
     wider than its parent; hug stays hug.
   - Text and containers grow to fit their content unless `flow.height` is
     fixed (a badge stays round). Pictures and shapes keep their height.
   - Padding and gaps are capped at 24px.
   - Freely positioned blocks beside the root keep their stage geometry, so
     decoration stays put and is clipped by the page. One that runs from the
     stage's top to its bottom (an edge bar) runs the length of the page.
4. **Panels.** On a reflowed page the question and results panels follow the
   slide instead of floating over it, and the slide is only as tall as its
   content so the panel isn't a screen away.
5. **The rules live in the renderer** (`crates/render/src/flow.rs`), switched on
   by the `Reflow` context the player provides, so a studio phone view can use
   the same rules.

## Consequences

- An author who builds slides in flow layout gets a phone layout for free. The
  sample courses in `examples/courses` are built this way.
- Slides with free-positioned content still letterbox on a phone. Converting
  them to flow is the way to make them reflow.
- Per-breakpoint `overrides` stay unrendered. If authors need to adjust a
  reflowed layout by hand, those are where the adjustments belong.
- A full-height decoration (an edge bar) stretches with the page. Other
  decoration keeps its stage geometry.
