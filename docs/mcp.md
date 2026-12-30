# Building courses with an AI assistant (MCP)

`scormcraft mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server.
Connect it to an assistant such as Claude Code or Claude Desktop and you can ask, in
plain words, for a course to be written, imported, changed or exported.

It works in two places:

- **The SCORMCraft app.** Turn on *AI assistants…* (in the course library's … menu, or
  File > Settings) and the assistant can work on the courses in your library: list
  them with `app_courses` and use `app:<course id>` as a tool's `path`. Changes appear
  in the app as they are made, and each is saved in the course's history.
- **Course folders** on your disk: a `course.json` with its pictures, audio and video
  beside it in `media/`. Open one in the app with File > Import course (from
  `course_package`), or send the export straight to your LMS.

## Set it up

### With the SCORMCraft app (Mac, Windows, Linux)

1. In SCORMCraft, open **AI assistants…** and turn on **Let AI assistants edit my
   courses**. The dialog shows the exact setup for your computer, with Copy buttons.
2. **Claude Desktop:** Settings > Developer > Edit Config, and add to `mcpServers`:

   ```json
   "scormcraft": {
     "command": "/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft",
     "args": ["mcp"]
   }
   ```

   Restart Claude Desktop.
3. **Claude Code:** `claude mcp add scormcraft -- /Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft mcp`

The app program answers `mcp` itself, so there is nothing else to install. Keep
SCORMCraft open while the assistant works.

On **Windows** and **Linux** the program is wherever SCORMCraft is installed: the
AI assistants dialog shows the exact path and command for your computer, ready to
copy. On Windows that is usually
`C:\Program Files\ScormcraftStudio\scormcraft-studio.exe`, and the Start menu lists
the app as *ScormcraftStudio*. For the Linux AppImage it is the `.AppImage` file itself, so keep it where it
is (or update the config if you move it).

### From source

```sh
cargo build --release --locked -p scormcraft-cli    # target/release/scormcraft
claude mcp add scormcraft -- /path/to/scormcraft mcp
```

Exporting a course folder needs the course player. With the SCORMCraft app installed
on a Mac it is found on its own; anywhere else, set `SCORMCRAFT_PLAYER_DIR` to a built
player (`cd apps/player-web && dx build --platform web --profile player --debug-symbols false`). Courses in
the app are exported by the app.

## Tools

**Courses**

| Tool | What it does |
| --- | --- |
| `app_courses` | The courses in the SCORMCraft app, as `app:<id>` paths. |
| `course_create` | A new course with one scene and one slide, in a folder or in the app (`path: "app:"`). |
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
| `quiz_add` | A graded question: multiple choice, true or false, fill in the blank, matching or sequence (steps in order). |
| `media_add`, `media_list` | Bring a picture, sound, video or font into `media/`; see what's there and what's used. |
| `themes_list`, `theme_apply` | The built-in theme packs, and restyling a course with one (or a `.scormcrafttheme` file). |
| `skins_list`, `skin_apply` | Put a course inside a player skin: a built-in one, a `.scormcraftplayerskin` file, or a folder the assistant made with `skin.json` and its artwork. |
| `skin_picture`, `skin_check` | See the skin with a slide on its screen, with its parts outlined or its buttons pressed; check a skin and pack it as a file to share. |
| `variable_add`, `variable_list` | Course variables (scores, choices, progress) triggers can set and test. |
| `trigger_add`, `trigger_list`, `trigger_remove` | Make a slide react: an event (click, slide start, timeline, variable change, quiz pass…), optional conditions, and actions (go to a slide, show a layer, set a variable, change a state…). |
| `layer_add` | A layer over a slide (feedback, a pop-up, a dialog) for triggers to show. |
| `state_add` | A named state for an object (Selected, Visited, or your own) with what changes in it. |
| `slide_picture` | A picture of a slide, with its question panel, on a desktop or a phone, or a numbered sheet of the whole course, so the assistant can see and fix its own layout. Needs Chrome, Edge, Brave or Chromium on the computer (`SCORMCRAFT_BROWSER` names another). The browser runs without a window, with a throwaway profile, no scripts and no network. Videos and embedded web pages show as empty boxes. |
| `voices_list`, `narrate` | Spoken voiceover with subtitles, from speaker notes or given text. Needs the voices: Download voices in the app, or `scormcraft voices <folder>` and `SCORMCRAFT_KOKORO_DIR`. |
| `guide`, `new_ids` | How to write slide JSON, edit operations and player skins by hand, and fresh ids. |

**Checking and sharing**

| Tool | What it does |
| --- | --- |
| `a11y_check` | The accessibility check (alt text, names, captions, contrast, text size), and a fix for text that's too small. |
| `review_copy`, `review_comments` | A copy reviewers comment on in a browser, and reading their comments file. |
| `course_import` | Storyline `.story`, PowerPoint `.pptx`, a SCORM zip or a SCORMCraft `.json`, into a new course folder or the app (`path: "app:"`), with a list of anything that didn't carry over. |
| `course_export` | A zip for an LMS (`scorm12`, `scorm2004`, `xapi`, `cmi5`), a Common Cartridge (`imscc`, written to an `.imscc` file) a website (`web`), or a project to go on with in PowerPoint (`pptx`) or Articulate Storyline (`story`, experimental), with a list of anything that didn't carry over. |
| `export_check` | Is the zip ready to upload (to SCORM Cloud or any LMS)? Manifest at the root, identifier, schema version, launch page and every listed file present, safe paths, and it reads back. |
| `course_package` | One zip the app opens with File > Import course. |

## Try it

> Make a five-minute fire safety course in ~/Courses/fire: a title slide, the four steps
> if you discover a fire, the PASS extinguisher steps, and two quiz questions. Use the
> Field Manual theme, narrate it from the notes, check accessibility, and export it for
> SCORM 2004 ready for SCORM Cloud.

> Import ~/Downloads/onboarding.story into ~/Courses/onboarding, add a three-question
> quiz at the end, and export it for SCORM 1.2.

> Make the player of ~/Courses/onboarding look like a car radio from the 80s: two knobs
> for back and next, a green display with the slide number, and a push button for submit.

## Safety

**The connection to the app** is off until you turn it on, and only listens on this
computer (127.0.0.1). The app writes a fresh random key to a file only your user account
can read; a request without it is refused, as is anything sent by a web page. An
assistant can work on courses, their files, themes and voiceover, but can't delete
courses, reach your account or make review links. Every save names the version it was
based on, so nothing you saved in the meantime is overwritten; if you have unsaved edits
when the assistant saves, the editor tells you rather than replacing either.

**Course folders:** the server reads and writes only the paths it is given. It won't
replace an existing file unless asked (`overwrite: true`); a course is saved in one step
and only when it validates; media is read only from inside the course's own `media/`
folder; and imports have the same size and depth limits as the app's.

An assistant acts on what it reads. Point it at files you trust, and check what it
changed (course history in the app, or `course_inspect`).
