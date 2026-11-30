# 0002: Theme packs

Status: accepted. Recorded 2026-10-24.

## Context

A designer makes a look in Claude and wants SCORMCraft to keep it: colours, fonts
and ready-made slides, shared by every course in an organisation, with the
colours switchable per course. The format of the file is in
`docs/themes/README.md`. This records the choices in the course format and the
server, which have to stay stable (see decision 0001).

## Decisions

1. **Theme colours are CSS custom properties.** `Color` accepts exactly
   `var(--pd-<key>)`, `<key>` matching `[a-z][a-z0-9-]{0,31}`. No fallback, no
   other property, nothing around it, so a colour still cannot inject CSS.
   `MAX_COLOR` went from 25 to 42 characters to fit the longest such reference;
   the other colour forms are bounded by their own patterns. Older builds
   reject a document that uses one (decision 0001, rule 3), so
   `SCHEMA_VERSION` moved to `1.2.0`.
2. **The stage defines the variables.** `--pd-primary`, `--pd-secondary`,
   `--pd-accent`, `--pd-background`, `--pd-surface`, `--pd-text`,
   `--pd-text-light`, `--pd-success`, `--pd-error`, `--pd-warning`, one per
   `theme.colors.palette` key (a palette key named like a fixed colour wins),
   and `--pd-font-heading` / `--pd-font-body`. They are set on the
   `.scormcraft-stage` root, so they are not defined in the player chrome outside
   it. Every colour in the renderer is written to CSS as a string (no SVG
   presentation attributes, where `var()` would not resolve), so a reference
   works wherever a colour does.
3. **`theme.colors.palette` and `theme.pack` are optional and skipped when
   empty.** A colourway is merged into `palette` when it is applied, and an
   entry named like a fixed colour also sets that colour, so code that reads
   the fixed colours (the stage background) follows the colourway. The
   renderer never sees a colourway; it only sees the merged theme.
   `theme.pack` (`{ id, version, colorway }`) is the link back to the pack, for
   offering its templates and colourways. The theme itself is a copy.
4. **The font registry is emitted.** `FontEntry`s with `source: "uploaded"`
   become `@font-face` rules in the stage (player and studio alike), from the
   entry's `url` resolved against the media base. Google and system entries
   emit nothing: no stylesheet is fetched from another origin.
5. **Packs are stored per organisation**, in `theme_packs`, as the pack JSON with
   font and media paths rewritten to the organisation's uploaded assets. The
   assets are tagged `theme:<id>` and kept when a pack is replaced or deleted,
   because courses copy their paths.
6. **Built-in packs are installed per organisation, not served from the
   crate.** A font or picture has to be an asset of the organisation to be
   served at its media route, so the first list or read installs (and later
   refreshes, when the build has a newer version) each built-in pack the same
   way an import would. An organisation's own pack with a built-in's id is
   left alone.

   *Amended 2026-10-24:* built-ins can be deleted, and the deletion is kept in
   `removed_builtin_packs` so they aren't installed again. An import may take
   a built-in's id, whatever its version, and becomes the organisation's own
   pack.
7. **Permissions.** Reading is `ViewCourses`; importing and deleting are
   `UploadAssets`, as for assets (authors and up).

## Consequences

- Importing is the only way a pack's slides reach the server, and each template
  is checked as a slide in a throwaway course, so a template that points at
  something outside itself (a variable, a component, another slide) is refused.
- A course exported to SCORM must bundle the fonts its registry names; the
  exporter has to read `course.fonts` for that.
- Hex colours in a template don't follow a colourway. That is the designer's
  choice, and the README says so.
