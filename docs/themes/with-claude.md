# Making a theme pack with Claude

Claude is one way to make a [theme pack](README.md). Its packs follow the same
format, and go through the same checks, as packs made any other way. This page
is the routine that works: what the designer asks for, and the order Claude
works in.

**For the designer.** Design the theme and the slides in Claude as you
normally would (a page, a few key slides, the fonts you want). When you like
it, say:

> Make a SCORMCraft theme pack from this design. Read `docs/themes/README.md` in
> the SCORMCraft repo for the format, and start from `docs/themes/starter/`. Name it "..." with colourways "..." and
> **layouts** for cover, divider, concept, steps, checklist, quiz and summary.
> I'm attaching the font files.

Check what you get with `scormcraft theme check`, the same as any other pack (see
[making and checking a pack](README.md#making-and-checking-a-pack)). Then
import the file at **Courses > Import theme** and try it on a course:
apply it, flip through the colourways, insert every template.

**For Claude.** Work in this order, and tell the designer what you chose:

1. **Palette.** Map the design's colours onto the ten roles and add palette
   names for the rest. Write down the default values. Then define each
   colourway as a palette over those names, with sufficient text contrast in
   each.
2. **Fonts.** Get the font files (ask the designer for them; don't fetch from
   Google). Put them in `fonts/`, add a `fonts` entry for each with its
   weights, and set `theme.fonts.heading`/`body`. If there are none, use
   system fonts and say so.
3. **Layouts.** For each category (cover, divider, concept, steps,
   checklist, quiz, summary), build a layout as described in
   [layouts](README.md#layouts): a root container named `Layout: <category>` in flow,
   every text named by role, item parts inside `Item 1`. Use `var(--pd-...)`
   for **every** colour that should follow the colourway, and
   `var(--pd-font-heading)` / `var(--pd-font-body)` for fonts. Use only the
   HTML and styles above in text. Give every block a unique, well-formed id
   (use real UUIDs). Sample slides with real words are optional extras.
4. **Questions.** Build quiz templates as `"type": "quiz"` slides with a real
   `question`; never a `quiz-pool`.
5. **Images.** Put any picture in `media/` and refer to it as `"media/name.png"`.
   Use SVG files for flat art only if the colours won't need to change.
6. **Write** `theme.json` with the `$schema` line first, as the starter has it,
   put it at the top of the zip with `fonts/` and
   `media/`, and name the file `<name>.scormcrafttheme`.
7. **Check before handing it over.** If you can run commands, run
   `scormcraft theme check` on the folder and `scormcraft theme pack` to zip it, and
   fix everything it reports. Otherwise check by hand: every path in `theme.json` is in
   the zip; every template has the fields above; each colour is a literal or an
   exact `var(--pd-name)` whose name exists in `theme.colors` (fixed colour or
   `palette`) **and** in the colourways that are meant to change it; the
   version is a new, higher `major.minor.patch` if the pack replaces an earlier
   one.

When SCORMCraft refuses a pack, the error lists each problem with its JSON path.
Fix those and re-zip.
