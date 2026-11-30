# 0005: The theme pack format is a public standard

Status: accepted. Recorded 2026-10-26.

## Context

Theme packs (decision 0002) were designed around one way of making them:
a designer works in Claude, and Claude writes the pack following
`docs/themes/README.md`. Nothing in SCORMCraft depends on that. The importer
reads a zip and checks it, whoever made it. Designers also want to make packs
by hand, with scripts, or from other design tools, and to know that what works
today keeps working. That needs a spec that doesn't address Claude, a way to
check a pack without a running SCORMCraft, and a stated rule for how the format
changes.

## Decisions

1. **`docs/themes/README.md` is the spec, and it is tool-neutral.** It is
   titled with the format version. Asking Claude for a pack is a guide of its
   own (`docs/themes/with-claude.md`) that points back to the spec.
2. **`scormcraftThemePack` is the format version, and format 1 only grows.**
   New optional fields, template categories, block types and styles are
   allowed within 1. A field's name and meaning never change. A change an
   older reader would misread is format 2, and SCORMCraft keeps reading 1. This
   is decision 0001's rule applied to packs. The slides inside templates stay
   under the course format's own version.
3. **Unknown keys stay errors**, so mistakes are caught. The one exception is
   `$schema`: a pack may name the JSON Schema so editors check it. SCORMCraft
   keeps the value with the pack but never reads it.
4. **The schema has a public URL**:
   `https://tryscormcraft.com/schemas/theme-pack/1.json`, served
   from the help site (`static/schemas/theme-pack/1.json` in scormcraft-site).
   That is a copy of `docs/themes/theme-pack.schema.json`, so update it
   whenever the schema changes. A format 2 schema gets its own URL, and
   `1.json` stays as it is.
5. **The checker is the importer.** `scormcraft theme check` and
   `scormcraft theme pack` (in `apps/cli`) call `Package::from_zip`, the
   function the server's import calls. A folder is zipped in memory first.
   There is no second set of rules to drift. The schema stays an outline,
   because the slides' full rules live in `scormcraft-core`.
6. **There is a starter pack** in `docs/themes/starter/`, written by
   `crates/theme-packs/tools/layouts.py` like the built-in packs. A test
   checks that it is valid and has a layout for every category.

## Consequences

- Anything that adds to the pack format updates the spec, the schema in both
  places, and, if the starter should show it, the generator.
- Only the version rule can't be checked offline: an import of an `id` that
  is already installed still needs a higher `version`.
