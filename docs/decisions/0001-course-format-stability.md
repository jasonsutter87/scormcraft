# 0001: Course JSON format stability

Status: accepted for the rules, proposed for the upgrade step. Recorded 2026-10-23.

## Context

The course document (`scormcraft_core::schema::Course`, serialised with serde)
is SCORMCraft's long-lived format. The server keeps saved revisions in
`course_revisions` (the newest 100 per course, one a day for 90 days, and any
named or reviewed one; older ones are pruned), the studio edits it, and SCORM, xAPI and HTML exports
will ship it inside packages that LMSs keep for years. Any course saved
today has to load in every later build.

The types were designed as a clean break from Lectern's schema (see
ARCHITECTURE.md, "Domain model decisions"), and `lectern-import` converts
older Lectern files before they reach `scormcraft-core`. Inside SCORMCraft, every
document so far is `schemaVersion` `1.0.0`, and nothing reads that field
except to check that it is semver.

## Decision

1. Wire names (field names, `type`/`kind` tags, enum values) never change
   once released. New behaviour gets new names.
2. Serde default values count as part of the format. A stored document
   that omits a field keeps meaning the default it was written under.
3. New fields are optional or defaulted, so older documents still decode.
   Adding an enum value is allowed, but older builds will reject documents
   that use it (serde fails on unknown variants).
4. `SCHEMA_VERSION` follows semver: minor for additive changes, major for
   anything an older reader would misread.
5. Changes that need a major bump go through an upgrade step, described
   below, which has to exist before the first such change ships.

The conventions behind rule 1 (casing per enum, units, the dropping of
unknown fields) are listed in the `scormcraft_core::schema` module docs.

## Proposed upgrade step

- Read `schemaVersion` from the raw `serde_json::Value` before decoding
  into `Course`. Treat a missing field as `1.0.0`, not as the current
  version (today a missing field decodes as the current version, which is
  only safe while 1.0.0 is the only version).
- Apply ordered `Value -> Value` upgrades (`1.x -> 2.0`, `2.x -> 3.0`, ...),
  each a pure function with a fixture test. Then decode and validate.
- Reject documents with a newer major version than the build supports,
  rather than dropping what it does not understand (unknown fields are
  silently dropped today, see the schema module docs).
- Run the upgrade in `Course::from_json`/`from_value` and in the store's
  `from_json`, so stored revisions keep loading without a database
  migration. Rewriting old revisions in place is optional.
- Keep `lectern-import` separate. It converts a different format.

## Consequences

- Fields that turn out to be unused stay in the format (for example
  `player.modernPlayer` and a results slide's `passingScore`). Their doc
  comments say they are ignored.
- Naming inconsistencies already shipped (kebab-case slide types next to
  camelCase trigger types, seconds next to milliseconds) are permanent.
  Document them; don't fix them by renaming.
- `PlayerState` (resume data) is a second long-lived format. It isn't
  persisted yet, so it is not covered here. Its open issues are listed
  on the type and in `docs/reviews/02-archaeologist.md`.
