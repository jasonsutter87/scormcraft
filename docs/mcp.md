# Building courses with an AI assistant (MCP)

`scormcraft mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server.
Connect it to an assistant such as Claude Code or Claude Desktop and you can ask, in
plain words, for a course to be written, imported, changed or exported.

It works on **course folders** on your disk: a `course.json` with its pictures, audio
and video beside it in `media/`. It doesn't start the SCORMCraft app or touch the
courses inside it. When a course is ready, open it in the app with File > Import
course (from `course_package`), or send the export straight to your LMS.

## Set it up

Build the command-line tool:

```sh
cargo build --release --locked -p scormcraft-cli    # target/release/scormcraft
```

**Claude Code:**

```sh
claude mcp add scormcraft -- /path/to/scormcraft mcp
```

**Claude Desktop** (Settings > Developer > Edit Config), in `mcpServers`:

```json
"scormcraft": { "command": "/path/to/scormcraft", "args": ["mcp"] }
```

Exporting needs the course player. With the SCORMCraft app installed on a Mac it is
found on its own; anywhere else, set `SCORMCRAFT_PLAYER_DIR` to a built player
(`cd apps/player-web && dx build --platform web --profile player`), for example by
adding `"env": { "SCORMCRAFT_PLAYER_DIR": "/path/to/player" }` to the config above.

## Tools

**Courses**

| Tool | What it does |
| --- | --- |
| `course_create` | A new course folder with one scene and one slide. |
| `course_list` | The course folders in a directory. |
| `course_inspect` | An outline: scenes and slides with their ids, and any problems. |
| `course_get` | The JSON of the course, or of one scene, slide or block. |
| `course_edit` | Apply a list of edit operations, the same ones the studio uses. All or nothing: if one fails or the result doesn't validate, nothing is saved. |
| `course_validate` | Check a course. |

**Building**

| Tool | What it does |
| --- | --- |
| `slide_add` | A slide from its words (eyebrow, title, lead, items, buttons, an image, a footer), laid out by one of SCORMCraft's designs in the course theme. |
| `slide_redesign` | Lay out a slide in another design, keeping every word, id, trigger and animation. |
| `designs_list` | The designs, by family. |
| `quiz_add` | A graded question: multiple choice, true or false, fill in the blank or matching. |
| `media_add`, `media_list` | Bring a picture, sound, video or font into `media/`; see what's there and what's used. |
| `themes_list`, `theme_apply` | The built-in theme packs, and restyling a course with one (or a `.scormcrafttheme` file). |
| `voices_list`, `narrate` | Spoken voiceover with subtitles, from speaker notes or given text. Needs the Kokoro model (`SCORMCRAFT_KOKORO_DIR`). |
| `guide`, `new_ids` | How to write slide JSON and edit operations by hand, and fresh ids for them. |

**Checking and sharing**

| Tool | What it does |
| --- | --- |
| `a11y_check` | The accessibility check (alt text, names, captions, contrast, text size), and a fix for text that's too small. |
| `review_copy`, `review_comments` | A copy reviewers comment on in a browser, and reading their comments file. |
| `course_import` | Storyline `.story`, PowerPoint `.pptx`, a SCORM zip or a SCORMCraft `.json`, into a new course folder, with a list of anything that didn't carry over. |
| `course_export` | A zip for an LMS (`scorm12`, `scorm2004`, `xapi`) or a website (`web`). |
| `export_check` | Is the zip ready to upload (to SCORM Cloud or any LMS)? Manifest at the root, identifier, schema version, launch page and every listed file present, safe paths, and it reads back. |
| `course_package` | One zip the app opens with File > Import course. |

## Try it

> Make a five-minute fire safety course in ~/Courses/fire: a title slide, the four steps
> if you discover a fire, the PASS extinguisher steps, and two quiz questions. Use the
> Field Manual theme, narrate it from the notes, check accessibility, and export it for
> SCORM 2004 ready for SCORM Cloud.

> Import ~/Downloads/onboarding.story into ~/Courses/onboarding, add a three-question
> quiz at the end, and export it for SCORM 1.2.

## Safety

The server reads and writes only the paths it is given. It won't replace an existing
file unless asked (`overwrite: true`); a course is saved in one step and only when it
validates; media is read only from inside the course's own `media/` folder; and
imports have the same size and depth limits as the app's.
