# Slide designs

**Change design** shows the slide on screen laid out in every design, drawn
live in the course's theme, and replaces its layout in one click. It's the
same idea as werbos.design's section gallery: content and design are
separate, so changing design never loses a word.

Open it from **Design → Designs** or from a slide thumbnail's right-click
menu, **Change Design…**. One undo puts the old layout back.

## The designs

There are two families. The gallery opens on the one that suits the slide.

- **Title slides:** Split + list, Centred, Minimal, Colour card, Reversed
  split, Ink panel, Stacked + strip, Editorial.
- **Content slides:** Numbered grid, Cards, Numbered list, Checklist, Bento,
  One big + small, Steps, Full-width bands.

Every design is built in flow layout, so it reflows on phones (see
`decisions/0004-phone-reflow.md`). It uses theme colours and fonts, and the
theme's text styles by role, so it suits any theme pack.

## How it works

`crates/designs` does the work in two steps:

1. **It reads the slide's content by role.** The parts are eyebrow, title,
   lead, items (a mark, a title and a body each), buttons, media and footer.
   - A slide a design built names its blocks by role, and reads back
     exactly.
   - Any other slide is read by look. The largest text is the title. In a
     flow slide, the cards or rows are the children of the container with the
     most sibling groups of text. In a freely placed slide, each bold text
     starts an item, and text below it in the same column is its body.
   - Text that fits no role is kept as extra paragraphs.
2. **It builds the design from that content.** Every text, image, button and
   media block is kept, with the same id and content, so animations and
   triggers on it still work. Containers and decoration shapes are rebuilt;
   animations of dropped decoration go with it. A slide whose triggers name a
   container or decoration is refused rather than broken.

The tests run every design over every slide of the sample courses. Each
result must be a valid course with exactly the same texts.
