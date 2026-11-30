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
- **Add a voice.** Generate narration with captions, or record your own.
- **Publish anywhere.** SCORM 1.2, SCORM 2004, xAPI, or a plain website.
- **Get feedback.** Share a review copy; reviewers comment in their browser,
  with no account needed.
- **Make it yours.** Pick a skin for the app itself; the default, Classic, will
  feel familiar if you come from Storyline.
- **Keep it yours.** Courses live on your computer in an open format, and the
  app keeps itself up to date.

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

## Help and community

- **Learn:** the [help pages](https://tryscormcraft.com/docs/) and
  [blog](https://tryscormcraft.com/blog/).
- **Found a bug or have an idea?** [Open an issue](https://github.com/jasonsutter87/scormcraft/issues).
- **Want to help?** See [how to contribute](https://tryscormcraft.com/contribute/)
  and [CONTRIBUTING.md](CONTRIBUTING.md).
- **Security problem?** Please report it privately: [SECURITY.md](SECURITY.md).

## For developers

SCORMCraft is written in Rust with [Dioxus](https://dioxuslabs.com).

```sh
cargo build --workspace && cargo test --workspace
```

Building the apps, running the server, the CLI, the API and how releases are
signed are all in [docs/development.md](docs/development.md).

## License

[MIT](LICENSE). Bundled fonts keep their own licenses, listed in [NOTICE](NOTICE).
