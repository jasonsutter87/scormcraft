<p align="center">
  <img src="docs/brand/banner.png" alt="SCORMCraft: Leave Articulate. Keep every course." width="900">
</p>

<p align="center">
  <a href="https://tryscormcraft.com/download/"><b>Download</b></a> ·
  <a href="https://tryscormcraft.com">Website</a> ·
  <a href="https://tryscormcraft.com/docs/">Help</a> ·
  <a href="https://tryscormcraft.com/whats-new/">What's new</a> ·
  <a href="LICENSE">MIT license</a>
</p>

**SCORMCraft is a free, open-source eLearning authoring tool: the Storyline
alternative.** Build interactive courses on a design-tool canvas, bring your
Storyline, PowerPoint and SCORM files with you, and publish to any LMS.
No subscription, no account, no lock-in.

<p align="center">
  <img src="docs/images/welcome.png" alt="The SCORMCraft welcome screen: start a new course, open an example course, or import a course" width="820">
</p>

## What you can do

- **Bring your courses.** Open Storyline `.story` files, PowerPoint decks and
  old SCORM packages, and keep editing them.
- **Build like a designer.** Slides, layers, triggers, variables, quizzes,
  animation and a timeline, on a canvas that feels like a design tool.
- **Build with AI.** SCORMCraft is an MCP server: ask Claude (or any MCP
  assistant) for a course and it builds it in the app, live.
- **Add a voice.** Upload a recording or have a voice read your script, all
  on your own computer, with captions timed on its waveform.
- **Publish anywhere.** SCORM 1.2, SCORM 2004, xAPI, cmi5, Common
  Cartridge, or a plain website. Or go on in another tool: export to
  PowerPoint, to Adobe Captivate by way of PowerPoint, or to Articulate
  Storyline (experimental).
- **Get feedback.** Share a review copy; reviewers comment in their browser,
  with no account needed.
- **Make it yours.** Pick a skin for the app itself; the default, Classic, will
  feel familiar if you come from Storyline.
- **Keep it yours.** Courses live on your computer in an open format, and the
  app keeps itself up to date.

<table>
  <tr>
    <td width="50%"><img src="docs/images/editor-triggers.webp" alt="The SCORMCraft editor with the ribbon on top, slides on the left and the Triggers panel on the right, listing triggers as plain sentences"><br><sub><b>Triggers you can read.</b> Each one is a plain sentence, next to the slide it acts on.</sub></td>
    <td width="50%"><img src="docs/images/timeline.webp" alt="The timeline under a slide, with a bar for each object showing when it appears"><br><sub><b>A timeline.</b> Set when things appear and how long a slide runs.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/story-view.webp" alt="Story View showing a Training scene and an Exam scene with arrows between the slides"><br><sub><b>Story View.</b> Every scene and where each slide leads.</sub></td>
    <td width="50%"><img src="docs/images/captions.webp" alt="The Voiceover dialog with captions timed along the audio waveform"><br><sub><b>Voiceover with captions.</b> Highlight the waveform to time each caption.</sub></td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/courses.png" alt="The SCORMCraft course library with search, sort and course cards" width="820">
</p>

## Download

SCORMCraft runs on **Mac, Windows and Linux**. Get it from
[tryscormcraft.com/download](https://tryscormcraft.com/download/) or the
[Releases page](https://github.com/jasonsutter87/scormcraft/releases).
Open it and start building: there's nothing to sign up for.

**Coming from Storyline?** Import one of your `.story` files first. You'll get
a report of anything that changed on the way in.

## Build courses with AI (MCP server)

SCORMCraft includes a [Model Context Protocol](https://modelcontextprotocol.io)
server, so Claude Desktop, Claude Code or any MCP client can build courses for
you: designed slides from plain words, quizzes, layers, triggers and variables,
theme packs, accessibility checks, Storyline/PowerPoint/SCORM import, and SCORM
1.2/2004, xAPI, cmi5, Common Cartridge, web, PowerPoint or Storyline export, with a check that the zip is ready for SCORM Cloud
or any LMS.

1. In SCORMCraft, open **AI assistants…** (course library › **…**) and turn it on.
2. Copy the setup it shows into Claude Desktop (Settings › Developer › Edit Config):

   ```json
   "scormcraft": {
     "command": "/Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft",
     "args": ["mcp"]
   }
   ```

   or, in Claude Code: `claude mcp add scormcraft -- /Applications/SCORMCraft.app/Contents/MacOS/SCORMCraft mcp`
3. Ask: *"Make a five-minute fire safety course with a short quiz, and export it
   for SCORM 2004."* Changes appear in the editor as they're made.

The connection is off until you turn it on, local to your computer and
key-protected. It also works on course folders without the app
(`cargo run -p scormcraft-cli -- mcp`). Tools and safety: [docs/mcp.md](docs/mcp.md).

## Help and community

- **Learn:** the [help pages](https://tryscormcraft.com/docs/) and
  [blog](https://tryscormcraft.com/blog/).
- **What's coming:** the [roadmap](ROADMAP.md).
- **Found a bug or have an idea?** [Open an issue](https://github.com/jasonsutter87/scormcraft/issues).
- **Want to help?** See [how to contribute](https://tryscormcraft.com/contribute/)
  and [CONTRIBUTING.md](CONTRIBUTING.md).
- **Security problem?** Please report it privately: [SECURITY.md](SECURITY.md).

## For developers

SCORMCraft is written in Rust with [Dioxus](https://dioxuslabs.com).

```sh
cargo build --locked --workspace && cargo test --locked --workspace
```

Building the apps, running the server, the CLI, the API and how releases are
signed are all in [docs/development.md](docs/development.md). To build courses with
an AI assistant (Claude Code, Claude Desktop), see [docs/mcp.md](docs/mcp.md).

## License

[MIT](LICENSE). Bundled fonts keep their own licenses, listed in [NOTICE](NOTICE).

[![M8ven Score](https://m8ven.ai/badge/mcp/jasonsutter87-scormcraft-9x86zz)](https://m8ven.ai/mcp/jasonsutter87-scormcraft-9x86zz?s=readme)
