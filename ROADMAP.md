# Roadmap

Where SCORMCraft is going, release by release. Each release is a
[GitHub milestone](https://github.com/jasonsutter87/scormcraft/milestones), and
each piece of work is an issue in it, so this page and the issues stay in step:
the issues hold the detail and the checklists. What has already shipped is in
[CHANGELOG.md](CHANGELOG.md).

Plans change as people use SCORMCraft and tell us what they need. If something
here matters to you, or something is missing, comment on its issue or
[open a new one](https://github.com/jasonsutter87/scormcraft/issues).

## Two tracks

- **0.2.x: finish what's there.** Fixes and polish for what SCORMCraft already
  does: importing, editing, quizzes, publishing, the server.
- **0.3.x: new directions.** Working inside the LMSs schools and companies
  already use, teams editing together, live training, skins for the player, and
  courses inside other apps.

## 0.2.x: finish what's there

### [0.2.1: Polish and build](https://github.com/jasonsutter87/scormcraft/milestone/2)

- **Storyline courses come across the way they were built**
  ([#91](https://github.com/jasonsutter87/scormcraft/issues/91)): motion paths,
  hotspots, more effects and shapes, sliders, layer and state triggers,
  lightboxes, the course theme, cropped pictures, fonts and button styles. Driven
  by people importing real courses, and checked against sample projects from
  Storyline 360 and Storyline 3.
- **Big imports:** video-heavy Storyline files up to 1 GB in the desktop app.
- **SCORM packages published from Storyline** say to import the .story file,
  and keep their pictures, video and audio.
- Library polish, a smaller try-in-the-browser build, CI and release tidy-ups.

### [0.2.2: Editor productivity](https://github.com/jasonsutter87/scormcraft/milestone/3)

Rulers and guides, find and replace, saved styles, components, slide masters
(including Storyline masters imported as masters,
[#93](https://github.com/jasonsutter87/scormcraft/issues/93)) and animation
tools.

- **Dockable panels**
  ([#148](https://github.com/jasonsutter87/scormcraft/issues/148)): move, tab,
  split, float and close the editor's panels, and keep your layout.
- **Spell check as you type**
  ([#149](https://github.com/jasonsutter87/scormcraft/issues/149)), with
  suggestions and your own word list.

### [0.2.3: Quizzes and interactivity](https://github.com/jasonsutter87/scormcraft/milestone/4)

Richer quizzes, triggers, tracking rules, branching and player menus, including
quiz score variables for branching
([#96](https://github.com/jasonsutter87/scormcraft/issues/96)) and editing
every kind of trigger condition
([#97](https://github.com/jasonsutter87/scormcraft/issues/97)).

- **The player speaks the course's language**
  ([#155](https://github.com/jasonsutter87/scormcraft/issues/155)): Next,
  Submit, Correct and the player's other built-in words follow the course's
  language, in 15 languages to start.

### [0.2.4: Look, publishing and languages](https://github.com/jasonsutter87/scormcraft/milestone/5)

Visual effects, PDF and embed publishing, translation and accessibility tools.

- **Export a course as an MP4 video**
  ([#150](https://github.com/jasonsutter87/scormcraft/issues/150)), with
  narration and captions.
- **Review documents as PDF and Word**
  ([#151](https://github.com/jasonsutter87/scormcraft/issues/151)): slides,
  notes, scripts and quiz answers for reviewers to mark up.
- **The studio in other languages**
  ([#156](https://github.com/jasonsutter87/scormcraft/issues/156)): Spanish and
  Brazilian Portuguese first, then French, German, Italian and Indonesian.
- **Translate a course**
  ([#157](https://github.com/jasonsutter87/scormcraft/issues/157)): send its
  text to translators as XLIFF, bring each language back into the same course,
  and publish right-to-left languages such as Arabic and Hebrew.

### [0.2.5: Teams and server](https://github.com/jasonsutter87/scormcraft/milestone/6)

Review workflow, collaboration and self-hosted server features.

## 0.3.x: new directions

### [0.3.0: LMS-ready and teams](https://github.com/jasonsutter87/scormcraft/milestone/7)

Courses that live inside Canvas, Moodle, Blackboard, Brightspace and Schoology,
not just uploaded to them, and teams that edit together.

- **LTI 1.3** ([#100](https://github.com/jasonsutter87/scormcraft/issues/100)):
  courses launch from the LMS with the learner signed in, and update without
  re-uploading.
- **Grades and roster**
  ([#101](https://github.com/jasonsutter87/scormcraft/issues/101)): scores and
  completion go straight to the LMS gradebook.
- **Deep Linking**
  ([#102](https://github.com/jasonsutter87/scormcraft/issues/102)): pick a
  course from inside the LMS.
- **cmi5** ([#103](https://github.com/jasonsutter87/scormcraft/issues/103)) and
  **Common Cartridge**
  ([#104](https://github.com/jasonsutter87/scormcraft/issues/104)) exports.
- **Publish to Canvas** from the studio
  ([#105](https://github.com/jasonsutter87/scormcraft/issues/105)): not in 0.3.0;
  it follows once we can test it in Canvas.
- **An LMS compatibility suite** run before every release
  ([#106](https://github.com/jasonsutter87/scormcraft/issues/106)).
- **Multi-user authoring** on the self-hosted server: presence and cursors
  ([#107](https://github.com/jasonsutter87/scormcraft/issues/107)), soft locks
  and live edits ([#108](https://github.com/jasonsutter87/scormcraft/issues/108)),
  chat and nudges ([#109](https://github.com/jasonsutter87/scormcraft/issues/109)).

### [0.3.1: Live training](https://github.com/jasonsutter87/scormcraft/milestone/8)

Instructor-led sessions where learners follow the trainer
([#110](https://github.com/jasonsutter87/scormcraft/issues/110)), live quizzes
([#111](https://github.com/jasonsutter87/scormcraft/issues/111)) and group
activities ([#112](https://github.com/jasonsutter87/scormcraft/issues/112)), on
the same live layer as multi-user authoring.

### [0.3.2: Player skins](https://github.com/jasonsutter87/scormcraft/milestone/9)

Winamp-style skins for the learner player: the slide plays inside your own
artwork, with buttons that are part of the art
([#113](https://github.com/jasonsutter87/scormcraft/issues/113)), screen filters
([#114](https://github.com/jasonsutter87/scormcraft/issues/114)), a skin editor
([#115](https://github.com/jasonsutter87/scormcraft/issues/115)), a built-in
90s handheld skin ([#116](https://github.com/jasonsutter87/scormcraft/issues/116))
and skins made by describing them to an AI assistant
([#117](https://github.com/jasonsutter87/scormcraft/issues/117)).

### [0.3.3: Embed engine](https://github.com/jasonsutter87/scormcraft/milestone/10)

Courses inside your own app instead of an LMS: an embed SDK
([#118](https://github.com/jasonsutter87/scormcraft/issues/118)), a standalone
SCORM runtime for any package
([#119](https://github.com/jasonsutter87/scormcraft/issues/119)) and bite-sized
skill-card lessons ([#120](https://github.com/jasonsutter87/scormcraft/issues/120)).

## Ideas without a release yet

- Rebuild a course from a SCORM package published from Storyline when the
  .story file is lost ([#99](https://github.com/jasonsutter87/scormcraft/issues/99)).
- Smooth curved motion paths, auto-reverse, arc, circle and loop paths
  ([#95](https://github.com/jasonsutter87/scormcraft/issues/95)).
- Shapes that hold text keep their outline
  ([#98](https://github.com/jasonsutter87/scormcraft/issues/98)).
- Earlier ideas, waiting to be checked and split into issues: the "Old ideas"
  issues ([#57](https://github.com/jasonsutter87/scormcraft/issues/57)–[#66](https://github.com/jasonsutter87/scormcraft/issues/66)).
