# Changelog

What changed in each SCORMCraft release, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.3] - 2027-01-02

A second handheld skin, 360° pictures that can be looked around in on the server, and courses that resume and report correctly in Tin Canny (WordPress).

### Added

- **Brick, a second built-in player skin.** An original upright grey handheld from the late 80s, with a screen in four greens and faint scanlines: the pad goes back and on, A submits, B goes back, Start opens the menu and Select plays the slide again. It is on File › Player, beside Pocket.

### Fixed

- **Courses resume in Tin Canny (WordPress / LearnDash) and other LMSs that store resume data through PHP.** They started over on the first slide each time, because such an LMS gives the resume data back with one character changed. The player now reads it either way.
- **A SCORM 1.2 pass counts as finished in LMSs that look only for "completed"**, as Tin Canny does: the course reports "completed" just before "passed", so the lesson unlocks. A fail is reported as "failed" only. The result is what the LMS keeps.
- **A finished course is never reported as unfinished again.** When a course had to start over because its resume data was lost, it told the LMS "incomplete" over a completed or passed attempt. The player now reads what the LMS has recorded when it opens and never reports less.
- **360° pictures and video stayed flat in courses opened from a SCORMCraft server**: by link, in an LMS over LTI, or in a live session. The whole picture was shown at once, with its markers in the wrong places. They can now be looked around in there too. SCORM and other packages were not affected.
- **AI assistants can replace a course zip of any size.** Over 16 MB, as a course with video or narration often is, `course_package`, `course_export` and `review_copy` refused to write over a zip they had made themselves, also when told to (`overwrite`), and said SCORMCraft hadn't made it.

## [0.3.2] - 2026-12-31

A small release for Linux: the AppImage opens on newer systems again, and the `.deb` installs what it needs.

### Fixed

- **The Linux AppImage opened with a blank window** (#384) on newer systems such as Ubuntu 26.10. It now brings the parts of WebKit that draw the studio, and leaves the graphics libraries to the computer. It also brings what it needs for MP3, WAV, Ogg and WebM and for secure web pages. MP4 may not play in the AppImage; the `.deb` can play it with `gstreamer1.0-libav` installed.
- **The Linux `.deb` asks for the packages it needs**, so apt installs them with it.
- Every release now opens the AppImage and the `.deb` on Ubuntu, and the AppImage on Fedora, and stops if the window is blank.

## [0.3.1] - 2026-12-30

Live training, and courses that look and work like your own: take a class through a course together, dress the player in your own artwork, teach software by doing it, and play courses inside your own app.

### Added

- **Live training** (#110). On a SCORMCraft server, take a class through a course that is shared by link: File › Export › Start a live session gives a code for learners to type at `/join`. Their slides follow yours, and you see who is here and who is done with the slide. Let them look around on their own, bring them back, take someone out, or stop others from joining. Learners who come from an LMS are asked to join, and their results still count there. `docs/live-training.md` has the details.
- **Live quizzes** (#111). In a live session, the class answers a question together: each answer is locked once given, and a chart shows everyone how it went when the trainer shows the results. A leaderboard, with who was first, is optional. Answers count toward the course's score as ever.
- **Group activities** (#112). In a live session, divide the class into teams that work on one slide together: a drag-and-drop, a scenario, a hotspot hunt or a question. Everyone sees what their teammates do, and a piece someone is moving is locked to them.
- **Player skins, as a format** (#113). A course can play inside your own artwork: hot zones on it work the player, with pictures for hover and press, keys and a click sound, and displays show the title, the slide and the progress in a font of your own. Every hot zone is a real button with a name. On a small screen the standard player takes over, and every export carries the skin. `docs/player-skins.md` has the format.
- **Skin picker and hot-zone editor** (#115). File › Player › Skin: start from a picture of your own or open a skin file, drag the screen, the hot zones and the displays onto it, choose what each does and its keys, and try the course in it. A skin can be saved as a file for other courses.
- **Pocket, a built-in player skin** (#116). An original handheld console from the 90s: a D-pad for back and next, A to submit, B to go back, Start for the menu, and a screen in four greens. It is on File › Player.
- **Player skins with an AI assistant** (#117). Ask for "a player that looks like a 90s handheld": the assistant draws the artwork, writes the skin, sees it with the course inside, and gets the same checks as a skin made by hand. New tools: `skins_list`, `skin_apply`, `skin_check` and `skin_picture`.
- **Courses inside your own app** (#118). `sdk/embed` is a small JavaScript package that opens a course in a dialog, on a page or full screen, in any web app and with no LMS. The app keeps the learner's place and gets the result: score, passed, right at the first try, retake. `crates/embed` is for Rust back ends.
- **SCORM packages from other tools without an LMS** (#119). The same package plays SCORM 1.2 and 2004 packages from Storyline, Rise and others, also ones in several parts.
- **Greet the learner by name** (#358). More › Variables › Add learner's name gives a course the learner's name and first name from the LMS: write `%Learner.FirstName%` in a text, or test it in a trigger. It works with SCORM, xAPI, cmi5, LTI and the embed package. Where there is no name, words of your own show instead.
- **JavaScript** (#359). For what triggers can't do: More › JavaScript holds functions for the whole course and a script for each slide, and triggers have the action Run JavaScript. Scripts read and set variables, show and hide objects and layers, and go to slides; Storyline's `GetPlayer().GetVar` and `SetVar` work too. They run in a sandbox, away from the page, the LMS and the internet, so a course from someone else stays safe to open. `docs/javascript.md` has the calls.
- **A way to Adobe Captivate** (#362). Captivate's own project format isn't published, so there is no file SCORMCraft could write reliably; the PowerPoint export is the way in, and the export page now says so. `docs/captivate.md` has the steps and what to expect.
- **360° pictures and video** (#360). Turn on "A 360° picture, to look around in" for a picture or a video file: the learner looks around by dragging, with the keyboard or with buttons, and comes closer. Set where they start, and pin markers, hotspots or anything else on the slide to a place in the picture: it turns along, and its triggers work as ever. PowerPoint, print and pages that can't show the view get the flat picture.
- **Software simulations** (#361). Insert a question slide › Software simulation: teach a program with pictures of it. In the Mac app, record the screen or one window while you do the task, and get a picture for each click; everywhere, add screenshots of your own. Mark where to click, write what to do, and paint over what is private. It becomes a demo to watch, a try that helps after a wrong click, a scored test, or all three, as ordinary slides that you can edit. The Mac app now needs macOS 12.3.
- **Hotspot questions made with a slide's own hotspots** are now answered by clicking them. Before, the player never marked them.
- **Screen filters for player skins** (#114). The slide on a skin's screen can look as on an old display: a few shades only, such as four greens, big pixels, or scanlines. The course doesn't change, questions beside the slide stay clear, and learners can turn it off. The accessibility check finds text that can't be read through the filter.
- **Export to PowerPoint** (#341). File › Export makes a `.pptx` to go on with in PowerPoint: text stays text, and pictures, shapes, sound, video, speaker notes, links, transitions and animations come along, with each scene as a section. A layer becomes a hidden slide that its button goes to. Questions become text, and variables and triggers other than clicks are left out; a list says what changed.
- **Export to Articulate Storyline, as an experiment** (#341). File › Export makes a `.story` project with the course's scenes, slides, layers, states, timing, variables and most triggers. Articulate doesn't publish the format, so it is written after files that Storyline saved, and has **not been opened in Storyline yet**: if you have it, please tell us how it goes in #341. Questions become text, and videos have to be put in again. The command line and AI assistants can make both (`pptx`, `story`).
- **Subtitles from a recording** (#332). In the Voiceover panel, Make subtitles from the recording listens to the narration and writes down what is said, with the times, in the narration's language; for a video on a slide it is in the video's settings. It runs on your own computer with Whisper, after a download you ask for (73 MB for the fast one, 224 MB for the one with fewer mistakes). You see how far it is and can cancel, it asks before replacing subtitles, and Undo brings the old ones back. A server offers it once it has a model: `scormcraft listener <folder>`. Check the words: it can mishear.
- **SCORMCraft on Intel Macs** (#331). The Mac app is now one app for Apple silicon and Intel, voices and subtitles included (they need macOS 13.4 or later on Intel). Copies already installed update as before. The download is bigger, since it holds both.
- **AppImage managers can update SCORMCraft** (#339). The AppImage says its version and where updates are, and each release has a `.zsync` file, so AppManager, AppImageUpdate and others find a new version and fetch only what changed. The app's own updates work as before.
- **Skill cards** (#120). New skill cards, above your courses, starts a short lesson in a phone's shape: a hook, a few cards and a quiz that explains each answer. A lesson can also be written as JSON and imported; `docs/skill-cards.md` has the format.
- **Export for your own app** (#120). File › Export › For your own app makes a zip with the course, the scripts that open it in a dialog in your web app, and a page to try it. `openCourse` has a `size`, for a dialog in a phone's shape.
- **A course back from a package published with Storyline** (#99). When the `.story` file is gone, import the published package: slides, text, pictures, shapes, layers, triggers, variables, and true or false and multiple-choice questions with their feedback are rebuilt to edit. Before, only its pictures and sound were kept. What can't be brought over is listed; the `.story` file still gives more.
- **Subtitles for a video on a slide** can be brought in from an `.srt` or `.vtt` file, one for each language.
- **Help › About thanks the sponsors**, who pay for the code signing of all the Craft apps: Alvaro Celis, Clark Wray, Endi Rabbit, yangtzu520, Evan Witek, and those who'd rather stay private. Thank you!

### Fixed

- **Importing subtitles no longer loses short ones.** Words left with almost no time, because the subtitle before runs into them, join it instead of disappearing.
- **A slide's own settings for the Next, Previous and Submit buttons work.** The studio kept them, but the player showed the buttons anyway.
- **`&`, `<` and `>` in WebVTT captions come in and go out as they should** (#345, thanks to LauraGPT). `R&amp;D` in a file showed as written instead of as `R&D`.
- **Importing a zip that only holds other courses says what to do.** For a zip with Storyline, PowerPoint or package files inside, the message is now to unzip it and import them one at a time.
- **Storyline import: a circle with text in it stays round.** It came in as a square. A slide with a background colour of its own keeps it, too.
- **PowerPoint import: objects that fly out keep that animation.** It was skipped.

### Security

- **Hardening** of the new features before their first release: live sessions, JavaScript in courses, player skins, courses inside other apps, subtitles from a recording, and the import of published Storyline courses.

## [0.3.0] - 2026-12-25

Ready for your LMS, and for your team: courses open from a link in your LMS, with grades sent back, cmi5 and Common Cartridge exports, and several people editing one course at once.

### Added

- **Export for cmi5** (#103). For an LMS that uses cmi5, the newer standard built on xAPI. The LMS gets completion, pass or fail and the score, each once per enrolment; it can set its own score to pass, open the course just to look at, and take the learner back to its own page when they leave. The learner's language and sound choices in the LMS are followed. The command line and AI assistants can make one too (`cmi5`), and check it.
- **Export as a Common Cartridge** (#104). An `.imscc` file brings a course into an LMS as content of its own: a module for each scene, a page for each slide, and a quiz for each scene's questions, with their feedback. Pages keep the slide's words, links, pictures, sound, video and narration, with its transcript; what a layer shows is on the page too, and a chart becomes a table. Matching, drag-and-drop and ordering questions are asked as several multiple-choice questions, as the format has nothing like them. It has no random draw either, so every question of a pool is asked. Animations, triggers, branching and questions built on the slide itself are left out. If the course is published on a server with an LMS connected, the cartridge starts with a link to the course itself. The command line and AI assistants can make one too (`imscc`), and check it. Tested in Moodle 5.3; `docs/development.md` lists what Moodle's import leaves for the teacher to set.
- **Open courses from an LMS with LTI 1.3** (#100). On a SCORMCraft server, connect an LMS under Account › LMS connections, and learners open your published courses from a link in it. The LMS signs them in, and the server keeps their place and score for the next visit. Tested in Moodle 5.3; `docs/lti.md` has the steps for Canvas, Moodle, Blackboard, Brightspace and Schoology.
- **Grades in the LMS's gradebook, and who has finished** (#101). When a learner who came from an LMS finishes, their score goes to its gradebook; if they take the course again, it keeps their best. If the LMS can't be reached, the grade is sent later. Under Account › LMS connections, see each class: who hasn't started, who has finished, their score, and whether the grade arrived. It needs the LMS's access token URL. Tested in Moodle 5.3.
- **Pick a course from inside the LMS** (#102). Where the LMS supports Deep Linking, a teacher adding an assignment or a link chooses from a list of your published courses, and the LMS makes the link, with a gradebook column if the course has questions. Tested in Moodle 5.3.
- **More ways to install** (#327). For Windows, a setup `.exe` that needs no administrator rights, and a portable `.zip` to unpack and run. For Fedora and openSUSE, an `.rpm`. The setup `.exe` updates itself; the other two tell you when there is a new version.
- **See who else is in a course** (#107). On a SCORMCraft server, everyone with the same course open sees the others: a badge for each in the title bar, a mark on the slide each is on, and their pointers on the slide itself. Click a badge to go to that person's slide. Behind a reverse proxy, WebSockets must be passed on (`docs/live.md`).
- **Edit a course together** (#108). On a SCORMCraft server, what anyone changes shows in the others' windows at once, and is saved together instead of one person's save shutting the other out. What someone has selected carries their name and can't be changed by others until they let go. Undo takes back your own changes only. Work done while the connection is down is put together with the others' when it is back.
- **Chat in a course, and ask someone to look at a slide** (#109). While others are in the course, a chat button shows beside their badges. Ask someone to look at the slide you are on, and they get a note with a button that takes them there. The chat is gone when everyone has closed the course; review comments are for what should stay.

### Fixed

- **The Linux app starts without `libxdo`** (#327). The `.deb` needed that library and didn't say so, and Fedora no longer has the version it wanted.
- **Quizzes in a Common Cartridge are imported** (#104). They were skipped, as a cartridge names a quiz's file in a way the import didn't look at. A cartridge's links to other tools no longer become empty slides.

### Security

- **Hardening** of the new features before their first release: connections to an LMS, editing together, Common Cartridge and cmi5 exports, and the app's updates.
- **An import has a time limit.** One that takes more than two minutes (ten in the app) is stopped, and says so, so a file made to be slow can't keep others from importing.

## [0.2.9] - 2026-12-24

Two fixes for SCORM courses that lost learners' results. Export your SCORM courses again and upload them to the LMS to get them.

### Fixed

- **A SCORM course opened in a window of its own reports to the LMS** (#106). It didn't find the LMS, so no progress or score was saved. Courses shown inside the LMS's page were not affected.
- **A SCORM 2004 course opened again after it was finished stays finished** (#106). An LMS that keeps to the standard began a new attempt, and the learner's pass was replaced by "incomplete". They now come back to where they were.

## [0.2.8] - 2026-12-23

Courses in every language, with a picker for learners and a voice for each, and a link to share any course.

### Added

- **Learners can change the language** (#157). A course with more than one language, exported as one package, has a language picker in the player's top bar. The learner keeps their place, answers and score, and the choice is remembered on their device. A language is offered once something on the slides is in it; what isn't translated yet shows in the course's own language.
- **Voiceover in every language** (#157). The Voiceover window has a language picker once a course has more than one: record or generate narration, and write subtitles, for each. Each recording keeps its own length, so a slide lasts as long as the one being heard. Remove takes out only the language shown. Where a language has none, learners hear the course's own.
- **Translate side by side** (#157). Under File › Export, a course with more than one language can show every text beside its translation, to type or check them in place. Search the texts, or list only those not translated yet. Undo works on it, and it follows the same rules as an imported translation: no new tags or links.
- **Share a course by link** (#65). On a SCORMCraft server, File › Export can put a course on a page that anyone with the link can open, with no account, and gives the code to show it inside another website. The page shows the version you published until you publish another, and File › History can publish an older one. It is kept apart from the studio, so nothing in a course can act as the person signed in. For that reason it doesn't remember a learner's place, and YouTube and Vimeo videos may not play there.
- **Videos can answer the questions** (#150). When you export a course as a video, have its questions answered right or wrong: the feedback shows, triggers on the answer do what they do, and the score slide shows the score. You can also pick the answer to any multiple-choice question, and the button to press on a slide with more than one way on. From the command line: `--answers right`, `--choices` to list what can be picked, and `--pick`.
- **A video's subtitles include those of the videos and sounds on its slides** (#150), not only the narration's. "On the picture" shows them on the videos.

### Fixed

- **Background layer settings have room.** In the Format pane, a layer's pattern, colour, scale, angle and opacity were squeezed onto one line; each now has its own labelled field.
- **A review document stops adding slide pictures at 256 MB** and says how many it left out, so a course with thousands of picture-filled layers can't use up the computer's memory.
- **The player works in a sandboxed frame** without an error about offline support.

### Security

- **Hardening** of the new sharing and video features before their first release: jumping to the end of a large media file no longer makes the server read all of it, and limits and checks on what a course can make the video export and the command line do.

## [0.2.7] - 2026-12-23

Two fixes: courses that stopped when an answer changed slide, and Copy buttons that copied nothing on Windows.

### Fixed

- **A course no longer freezes when an answer sends the learner to another slide.** With a "when answered right" or "when answered wrong" trigger that goes to a slide, pressing the question's Submit button stopped the course. This was in every version so far. A course you have already exported keeps the player it was exported with, so export courses that use such a trigger again.
- **Copy buttons copy in the Windows app** (#51). The AI assistants setup, review links and Copy as CSS said "Copied" and copied nothing. They now use the system's clipboard, and say so when a copy doesn't work.

### Security

- **ammonia 4.2.7** (RUSTSEC-2026-0716). SCORMCraft was not affected: course text never allowed the tags involved.

## [0.2.6] - 2026-12-22

Courses go further: out as a video, into other languages, and round to reviewers as a document, with a review status for every slide. Slides get curved motion paths, patterned backgrounds and more ways to shape an object.

### Added

- **Export a course as a video** (#150). File > Export in the desktop app makes an MP4 (H.264 and AAC, 720p or 1080p) that plays the course from start to finish, with its animations, transitions, narration, sound and video. Slides without narration stay long enough to read, or as long as you say. Subtitles go in a separate `.srt` file or on the picture, and a course in several languages is made in the one you pick. There is a progress bar, and it can be stopped. From the command line, `scormcraft video <course> -o course.mp4`. The course is played by Chrome, Edge, Brave or Chromium on your computer, and nothing is sent anywhere. Questions are shown but not answered, score slides are left out, and it says which slides only a click would have reached.
- **Motion paths that curve, and that come back** (#95). A custom motion path can curve smoothly through its bend points, and any path can go back to the start once it is done. Both are in the Animation pane.
- **Pattern and decoration backgrounds** (#61). Add dots, a grid, lines, stripes or checks to a slide's background layers, or a corner circle, rings, a wedge, a band or a glow, in any colour. The player draws them now too: before, such a layer in an imported course showed nothing.
- **Several shadows on one object, and corners rounded one by one** (#61), in the Format pane.
- **Review documents as PDF and Word** (#151). Export a handout for reviewers and subject experts: each slide as a picture with its text, notes, narration script, alt text and triggers in plain words, each layer, and the quiz questions with their answers and feedback. Choose which parts go in. The Word file opens with Track Changes on. In the Mac app, File > Export; from the command line, `scormcraft review <course> -o review.pdf` (or `.docx`). Slide pictures are drawn by Chrome, Edge, Brave or Chromium on your computer; the Word file is made without pictures, and says so, if there is none.
- **Review workflow** (#64). Threaded replies on review comments already existed; this adds the rest of the review ideas. Anyone who can comment, and reviewers on their own threads, can react to a comment with one of six reactions. Each slide has a review status (draft, in review, approved, changes requested) with a progress bar in the Review pane's new Progress tab; editing an approved slide puts it back in review. The library lists courses waiting on review, a course's review report downloads as HTML or CSV, and History can compare any saved version with the current one, slide by slide. None of this is written into the course or its exports.
- **Translate a course** (#157). Export every text of a course as XLIFF 1.2, XLIFF 2.0 or a spreadsheet (CSV) for a translator, and import the translation back as another language of the same course. Each text keeps a stable id, so a file still matches after slides are moved or other text is edited. Bold, links and line breaks in rich text come back exactly as they were. The import says which texts have no translation, which were translated from older wording, and which were left out; it is one undo step. Files are size-limited, DTDs and external entities are refused, and imported text is cleaned the way course text is.
- **Edit in any language of the course.** Once a course has a second language, the status bar picks the language you are editing, and the canvas, the Format pane and the inline editor read and write that language. Add languages from Export, under Translation.
- **One package per language.** Export a SCORM, xAPI or website package of a single language of the course.
- **Right-to-left languages.** For Arabic, Hebrew, Persian and Urdu courses the player runs right to left: the chrome is mirrored, the arrows point the other way, the left arrow key goes on, and text blocks read from the right. The editor shows and edits those texts right to left.

### Changed

- **Dark text on a dark background turns white when a Storyline project is imported** (#91), and the background stays as it is. The import notes list the slides it was done on. Text over a picture or a gradient is left alone.
- **Storyline's curved motion paths import as curves** (#95) instead of straight pieces, and paths set to play back to the start by themselves do.

### Fixed

- **A slide no longer opens tiny in the desktop app.** The editor could show a slide at 10% until the window or a pane was resized.
- **The command-line tools find the media of an unzipped package**, so a video made from one has its sound.

### Security

- **Hardening** of the new review, translation, review document and video export features before their first release: limits on how much one person or one file can ask for, stricter checks on imported translations, and no network access for the browser that draws slides and videos.

## [0.2.5] - 2026-12-22

One fix, for a fault in 0.2.4.

### Fixed

- **The studio's icons are back at their full size.** In 0.2.4 the ones in the toolbar, the panels and the status bar were drawn as dots.

## [0.2.4] - 2026-12-19

Richer visual authoring — image effects, masks, shadows, backdrops, gradient and picture fills, and stacked backgrounds — together with focus-order control, per-state alt text, a built-in icon library, and hardening of how inline SVG drawings are handled.

### Added

- **Image effects** (#239). Give an image block filters (brightness, contrast, saturation, blur and the like), a blend mode, or a duotone, and adjust them in the Format pane.
- **Preset masks** (#240). Mask a block to a shape — circle, rounded rectangle and other preset clip paths — without leaving the editor.
- **Block shadows** (#241). Add a drop shadow or an inner shadow to a block, with colour, offset, blur and spread.
- **Backdrop filter** (#242). Blur and tint whatever sits behind a block for a frosted-glass effect.
- **Gradient and picture fills** (#243). Fill a block with a linear or radial gradient, or with a picture, as well as a flat colour.
- **Stacked slide backgrounds** (#244). Layer more than one background on a slide — a colour, a gradient and an image together — and order them.
- **Focus order** (#247). Set the order in which the keyboard moves through a slide's objects, per slide; the player follows it.
- **State-dependent alt text** (#248). Give an object different screen-reader text in different states, so what is announced matches what is shown.
- **Icon library** (#249). A bundled set of Lucide icons with a searchable picker for shape icons, recoloured to the course.

### Security

- **Hardening** of how inline SVG drawings are checked before export, so an unusually heavy or malformed drawing is turned away rather than slowing a learner's browser or the editor.

## [0.2.3] - 2026-12-17

Ready-made interactions, sequence questions and charts, feedback you can design, and courses that go on working when the connection drops.

### Added

- **Ready-made interactions** (#63). Insert > Interactive, and the New Slide menu, add four slides that already work: cards to reveal, one at a time or several open; a button bar, with a panel for each button; and a carousel with Back and Next. They are ordinary buttons, texts, layers, states and triggers in the course's colours, so every part can be changed, and they work from the keyboard.
- **Sequence questions** (#63). Learners put steps in order by dragging them, or by picking a step and then its place, which also works from the keyboard. Scored, reported to an LRS and shown with the right order after the last try, like the other questions. Add one from the Quiz menu, from a spreadsheet (type `Sequence`, with the steps as its answers) or with the `quiz_add` tool, and ordering questions in QTI 2 files now come in as these.
- **Charts** (#63). Insert > Interactive > Chart adds columns, bars, lines or a pie. Type the numbers in the Format pane or paste the cells from a spreadsheet. One series takes the theme's colour, several take colours chosen to stay apart for colour-blind learners, and any of them can be changed. Screen readers get the numbers as a table, and the accessibility check asks for a title.
- **PowerPoint charts come in as charts**, with their numbers to edit. Column, bar, line, area, pie and doughnut charts are read; stacked, 3D and combined ones are simplified, and the import says so.
- **Courses that work offline** (#57). File > Player > Works offline makes an exported course keep its files in the learner's browser when it opens, so it goes on working if the connection drops. It is off unless you turn it on, and needs an https address.
- **Progress made while offline is sent later.** In an LMS, the player says when the connection drops, and sends what was missed when it is back, as long as the window stays open. Before, xAPI statements that couldn't be delivered were lost.
- A button with a Selected state tells screen readers whether it is the chosen one.
- **Feedback designed like the rest of the course** (#122). What a question shows after a right answer, a wrong one with tries left, the last wrong one, or one answer in particular can be a layer of its slide in place of the player's message. Pick a layer in the Format pane, under What learners are told, or start from a new one in the course's colours, then edit it like any other layer. It has the slide to itself while it shows, is announced to screen readers and takes focus; closing it goes on to another try or the next slide, unless its button goes somewhere itself.
- **Storyline feedback layers come in as layers** (#122), with their objects, timing and audio, including feedback by choice, where each answer has its own.

### Fixed

- **The player only says your progress is saved when it is.** In a course launched through xAPI, a learner who leaves while the LMS is busy, out of reach or asking for a new sign-in is told to keep the window open, and everything is sent again until it arrives. Before, the player said "saved" either way, and some of it could be lost.
- The feedback of one answer no longer contradicts the verdict, in words or in a layer. Where one answer may be picked and several are marked correct, any of them is right; before, none was.
- Statements reach an LRS in the order they were made, also when one has to be sent again.
- A trigger that leaves the course now shows that the learner has left when an LMS is listening. Before, the course stayed open, and nothing done after that was reported.
- Drawings with filters, such as shadows from Figma, Illustrator and Inkscape, are judged by how much they cover, so more of them are accepted, also beside picture fills and clip paths.
- Pasting or changing hundreds of objects at once in a very large course no longer takes longer with each one.
- An import with hundreds of notes shows the last ones too, and a file named `.svg` that isn't a drawing is refused with the right reason.
- A PowerPoint file that lists the same slide twice is imported, with that slide once. Before, the import failed.
- A slide's buttons work again after a layer that blocked them, such as a pop-up, closes. Until now they stayed dead until the learner left the slide.
- Layers are drawn over everything on their slide. An object high in the slide's stack, or an answer placed on it, could show through a layer.
- Storyline import: text on a layer whose master has no text styles takes the project's, not small plain text, and a question's number of tries comes over when Storyline writes it as a word ("one").

### Security

- An SVG drawing with thousands of elements inside each other is refused. Before, it could stop the app or a server.
- Hardening for 0.2.3. Importing Storyline, SCORM and PowerPoint files, drawings with filters, and looking up which courses use a file take a bounded amount of time and memory. On a server, files to import wait on disk rather than in memory while they arrive, at most two at a time for each person.

## [0.2.2] - 2026-12-16

The editor grows up: dockable panels, slide masters and components you can edit, find and replace, rulers, saved styles, finer animation and spell check. The studio also speaks Italian, Spanish and Brazilian Portuguese, the player speaks the course's language, and Rise 360 courses import as editable ones.

### Added

- **Storyline states keep what they add** (#91). A bar beside a menu item, a label over a tile, a tick on a dot: objects that a Storyline state draws over its object now come over and show in that state, and a picture that changes to another picture does too. Both can be switched off in the Format pane, under States.
- **Arrange the panels your way** (#148). Drag a panel by its name to either side of the slide, above or below it, onto another panel to share its place as a tab, or over the slide to let it float. Drag the edges to resize. The menu beside each name does the same without dragging, and opens a panel in its own window: Triggers and Animations can now have one too. Slides can be closed for more room, thumbnails grow with their panel, and the layout is remembered on your computer. View > Reset Panels puts everything back.
- **AI assistants can see their slides** (#53). The new `slide_picture` tool gives an assistant a picture of a slide, its question panel included, as a desktop or a phone shows it, or a numbered sheet of the whole course. It can then fix text that is cut off, overlaps or is hard to read. It uses the Chrome, Edge, Brave or Chromium already on the computer, offline and without opening a window.
- **Download voices** (#74). The app can fetch the voices that read a script aloud: press Download voices in the Voiceover panel or under File > Settings (360 MB, once), and take them out again there. Every file is checked, and a download that breaks off carries on. English voices no longer need espeak-ng, on Mac, Windows or Linux; other languages still do. `scormcraft voices <folder>` does the same for a server.
- **Storyline layouts come in as slide masters** (#93). A layout that several slides share becomes one master, objects and background, so changing it changes every slide. Until now each slide had its own locked copy. The contrast check reads text on what a master draws.
- **Save slides and components to a theme** (#59). New slide > Save this slide to a theme puts the slide and the course's components into a new theme or one of your own, for every course to use, and offers the file to share. Theme packs can carry components: they are in the Components menu of a course that uses the theme, and its templates can hold them.
- **One copy of a component can differ** (#59). Select a copy and the Format pane lists what is in it: change the words, picture, fill or visibility there for that copy only. Everything else keeps following the component, and Same as the component puts it back.
- **Edit a component or slide master** (#59). Double-click a copy of a component, or use Edit in the Components menu, to open the original on its own; Done changes every copy as one undo step, and copies keep their place and scale when it grows. Slides > Slide Master lists the course's masters: make one from the slide or from nothing, edit it, and put it behind one slide or all of them.
- **Finer animation** (#60):
  - **One paragraph or bullet at a time:** any effect but Typewriter can go through a text's paragraphs in turn.
  - **Custom effect:** move, resize, turn, fade or blur an object from one value to another. Several in a row carry on from each other.
  - **One after another** brings several objects (or what is inside a group, row, column or grid) in with a gap between them, and **Cross-fade** swaps two.
  - **Timeline:** start the selected objects at the playhead or at 0s, with their animations, and choose whether they stay for a set time, until the slide ends or for the whole slide.
  - **Reverse when going back** (Transitions): the slide leaves the way it came. The gallery also has Dissolve, Push Out, Cover, Uncover, Cube, Rotate and Morph, which until now only imported courses used.
- **Spell check** (#149). Misspelt words are underlined on the slide; right-click a text for suggestions, Ignore everywhere, or Add to my dictionary. Check Spelling (F7, or Home > Spelling) walks every text in the course: slides, layers, questions, feedback, notes, alt text, subtitles and the glossary. It works offline, in American and British English (a course in plain English accepts either). Other languages have no word list yet.
- Help > About thanks everyone who has written code for SCORMCraft, each name linking to them on GitHub. Thank you, Daniele Zecca (@DZCyberZec), for Rise 360 import, the Italian studio, the video guard, choosing an imported course's language and the Simple / Advanced interface.
- Several questions on one slide: a question pool can ask all its questions, or the ones it draws, in an order you set. Questions can be moved up and down, and more quiz slides added to a pool that already exists (#63).
- The look of questions belongs to the theme, and can be changed under File > Player: the header band, the answers' border, corners and picked colour, the Submit button's words, and a picture in the panel. Gradients and pictures in a theme now show; only plain colours did (#63).
- Matching and drag-and-drop questions are really dragged: answers are tiles the learner drags to their places, by mouse or touch. A tile can also be picked and then its place picked, which is how it works from the keyboard. They were drop-down lists (#63).
- Add questions from a spreadsheet: Insert > Quiz > Questions from a spreadsheet reads a CSV file of multiple-choice, true or false, fill-in-the-blank and matching questions, as slides or as a pool to draw from. Rows it can't use are listed with the reason, and there is an example file to start from (#63).
- Quiz questions: set how many tries a learner gets (for one question or the whole course), the points a wrong answer costs, and what learners are told after a right answer, a wrong one, or one answer in particular. The player already did all three, but only imported courses could use them (#63).
- A learner sent to review a topic after a wrong answer has a "Back to the question" button over the slides until they are back, so a review slide can sit anywhere in the course (#62).
- Choose what completes the course, in Course settings: every slide finished, a number or share of slides viewed, a quiz score, a variable, or a mix where all or any must be true. A rule no learner could meet says why, and a course that would be complete the moment it opens is pointed out (#62).
- **Every trigger in the course in one list** (#62), from All Triggers on the ribbon or "All in course" in the Triggers pane. Search it, show only those with a problem (a deleted slide, layer, object or variable, or nothing to do) or of one kind, open one to fix it, and switch on, switch off or delete many at once as one undo step.
- **Glossary and Resources can be edited in the studio.** File > Player has a card for each: add, change, remove and sort glossary words, and list links or uploaded files. The player already showed them, but only a course file edited by hand could hold any.
- **Glossary words in slide text** (#57). The first time a glossary word appears in a text it is underlined with dots; learners point at it, press it or reach it with Tab to see what it means. Turn it off with "Mark glossary words in slide text" (`player.glossaryInText`).
- **Learners choose how subtitles look.** The Aa button next to CC sets their size (up to 2.4 times), colours (white on black, yellow on black, black on white) and whether they sit at the top or bottom, with a sample. The size and colours also apply to the subtitles on videos, in browsers that allow it.
- **The player remembers the learner's choices** (#57): subtitles, volume and speed carry over to the next visit on the same device. Nothing is sent to the LMS.
- **Design the subtitles** on File > Player: size, colours, background strength, place, and whether they start on.
- **Rulers and guides** (#58). Turn on Rulers on the View tab, then drag a guide from a ruler onto the slide. Objects snap to guides, and guides snap to objects, the slide's centre and the grid. Arrow keys move a focused guide, Delete or dragging it off the slide removes it, and they can be locked. Guides are saved with the slide and learners never see them.
- **Saved styles** (#58). Save a text's or a button's look under a name in the Format pane, then give it to others from the style list. "Update the style" restyles everything that uses it. Your styles stay when you switch to another design. Course format 1.7.0 (`theme.savedStyles`).
- **Move objects between a slide and its layers** from the right-click menu. Their effects move with them, and triggers keep working.
- **Copy as CSS** in the same menu copies an object's look, with theme colours and fonts written out.
- **Find and replace in the whole course** (#58), on the Home tab or with ⌘F / Ctrl+F. It searches slides, layers, masters, components, questions, answers, feedback, alt text, notes, subtitles, the glossary and button labels, in every language of the course. Each match is listed in context with a way to go to it; untick the ones to leave alone. A word that is half bold is still found and keeps its formatting, the replacement follows the capitals of what it replaces, and it is all one undo step.
- **Imports end with a check of their colours** (#91). When a Storyline, PowerPoint or SCORM import has text that is hard to read on what is behind it, the import opens a list: one row per colour, showing the words as they look, with Keep, the nearest readable shade, white, black or any colour you pick. Nothing changes unless you apply it. The same choices are in File > Info ("Fix the colours…"), as one undo step.
- **Branch on the quiz score** (#96). Variables has a new "Add quiz score" button that adds the score percent, pass percent, score points, pass points and maximum points as variables the player keeps up to date. Triggers can test them ("if Quiz.ScorePercent ≥ Quiz.PassPercent, jump to Certificate") or run when they change, and nothing can set them by mistake. Storyline triggers that test a quiz's score now import instead of being skipped. SCORMCraft keeps one score for the whole course, so the import notes say when a file tests more than one quiz.
- **The trigger editor edits every condition** (#97). "Add an object state" makes a trigger wait for an object to be, or not be, in a state, and a variable can be compared with another variable instead of a typed value. Renaming a state now also updates the triggers that test it or run on it.
- **The studio speaks Italian.** Pick Italiano under File > Settings > Language, or in Appearance; the studio also starts in Italian when your browser or Mac is set to it. The catalog (`crates/i18n/catalogs/studio/it.json`) covers every studio text, and the animation category "Exit" is now its own entry so languages can tell it apart from the player's Exit button.
- **A Simple interface for the studio.** A new Interface setting (File > Settings, or the Simple | Advanced switch in the status bar) offers Simple, which hides the Design, Transitions, Animations and View tabs and the trigger, layer, timeline and Story panes, so editing text, checking questions, previewing and publishing are calmer. Advanced, the default, shows every tool; nothing is removed, and slides keep their triggers and layers. In Simple, a slide with layers gets an "Edit: <layer>" button for each one, and a note offers to switch to Advanced only when the slide has triggers beyond gating, variables and layers. The choice is kept, like the language.
- **Video guard.** A course can hold Next (and the LMS's completed status) until each video on the slide has run its whole length on the clock from the moment it appeared, on phones and tablets only or everywhere. Playing at 2x, skipping or pausing doesn't shorten it; fullscreen, play, pause and volume stay free. Pressing Next early shows "Please wait" with the time left, "Video 1 of 2" when there are several. Course format 1.6.0 (`navigation.videoGuard`: `off`, `mobile`, `always`); older courses open unchanged and the guard is off. The wait counts from when the video's length is known, covers every video on the slide (the countdown shows when the last one ends), carries on across a lightbox, and holds the LMS's completed status until each visited slide with a video has been waited out once; a slide already waited out (and saved in the resume data) doesn't wait again. A video that is still loading holds Next until it plays or fails to load. Not covered: YouTube and Vimeo videos (their length isn't read) and audio blocks; only the course's own video files are guarded.
- **Articulate Rise 360 packages import as editable courses** (related to #99). Importing a SCORM package exported from Rise 360 now rebuilds the course instead of keeping it as an opaque embed: text, lists, images, video and audio, multiple-choice quizzes drawn on the slide, and tabs and accordions as buttons that open their own layers. The theme colour, the package's fonts, the cover and the logo come across too. Not reproduced: Rise's navigation, the "Continue" gating, completion rules, block animations, and interactive blocks other than those above, which are kept as text. When the Rise data cannot be read, the import falls back to converting the package's pages as before.
- **Choose the language of an imported course.** The library has a "Course language" picker next to Import. Left on "Automatic", the course keeps the language the file declares and falls back to the studio's language when it declares none; pick a language and the imported course is moved to it, with the labels the importer generates built in that language. The import route takes `language` and `default_language` for the same, and answers 400 for a tag the player has no catalog for. A SCORMCraft course file keeps its own language under the default.
- **The studio speaks Spanish and Brazilian Portuguese** (#156). Pick a language under File > Settings > Language, or in Appearance; the menus, ribbon, panels, dialogs and messages switch at once, without reloading. The first time it starts, the studio follows your browser's or Mac's language, and English stays the fallback. Your courses keep their own language. Translations live in `crates/i18n/catalogs`, one file per language, with a glossary of the terms they use; a test fails if any studio text is missing a translation, so new text can't ship in English only.
- **The player speaks the course's language** (#155). Learners see Next, Back, Submit, Correct, Try again, results, the exit dialog, menus and screen-reader labels in the course's language: English, Spanish, Brazilian Portuguese, French, German, Italian, Dutch, Indonesian, Polish, Turkish, Japanese, Korean, Simplified Chinese, Vietnamese or Thai (any other language gets English). Labels you set in the player's layout still win. Set the course's language under Course settings > Language; changing it moves the course's text to the new language in one step you can undo (nothing is translated), and the preview restarts in it.

### Changed

- **Smaller downloads** (#48). SCORMCraft in the browser (tryscormcraft.com/try) is about 30% smaller to load: the fonts given to Storyline imports are fetched when an import needs them, and the code is built for size. Every exported course is about 250 KB smaller too: the player no longer carries the editor's translations or debugging data.

### Fixed

- **Several questions on one slide are graded together.** A trigger that left the slide when the first one was answered right made the player drop the other answers, so a learner could score too low. The LMS is also told about an answer whose trigger leaves the slide.
- A trigger that submits again after a wrong answer no longer stops the player.
- A button that submits all answers leaves out those already checked and not changed since, so they no longer use up attempts. After "Try again" the same answer can be sent again.
- A branching path that comes to the same slide twice plays it, and counts its questions, once.
- Find no longer slows down when a long text has thousands of matches.
- `slide_picture` works when the temporary folder's name has an accent or a quote in it, as it can on Windows.
- **Save to a theme in an Indonesian course** closed the studio with an error. It works now.
- A text box grows as you type on the slide, so the last lines are no longer cut off. Words in a theme colour keep that colour while you edit them, and light ones are typed on dark paper, where they can be read.
- The waveform in the Voiceover panel shows through its subtitles again; they covered the part they are timed to.
- An object that has not come in yet, or has faded out, can no longer be clicked, tabbed to or read by a screen reader.
- New text on a dark slide is written in a light colour, not black.
- Moving an object on the timeline takes its motion paths with it when they have a start time of their own.
- The Animations pane says "Exit", not "Exit (animation)", and opens the effect just added.
- With several questions on a slide: "Continue" no longer leaves before the rest are answered, "Try again" on one keeps what was entered in the others, each question says how it went, and a right answer shown after the last try stays.
- The preview under File > Player opens on the slide being edited in a course with locked scenes, not on the first slide with "That part of the course isn't available yet".
- Words on a picked answer stay readable when the theme gives it a dark colour.
- The studio no longer scrolls sideways in a narrow window: below 1280px the status bar shows its buttons as icons.
- After the last try, matching, drag-and-drop and fill-in-the-blank questions show the right answer, as the message says they do.
- A matching question whose terms share an answer no longer marks the learner wrong for picking the "other" one.
- Matching questions shuffle their answers. They were only listed backwards, so the last answer always belonged to the first term.
- Deleting a variable that a course completion rule tests now counts that use in the warning and takes the rule out, instead of leaving a course nobody can complete.
- Escape closes the trigger and variable dialogs whatever is in focus. With a list or a field in focus it did nothing.
- A sentence with bold, a link or other formatting in it no longer breaks onto a new line at each change, when its text isn't in a paragraph (as in hand-written and some generated courses). The Typewriter effect did the same while it typed.
- The preview on File > Player starts again with each change, as it was meant to.
- In the player, closing a dialog or panel gives keyboard focus back to the button that opened it. It was lost, so keyboard and screen-reader users started again from the top of the page.
- Subtitles on a voiceover whose length isn't recorded play to the end instead of stopping at the first one.
- The updater could leave the old copy of the app behind when two of its steps ran at the same moment.
- The Format pane's Weight list shows and offers every weight, from Thin to the heaviest. A semi-bold or extra-bold heading used to read "Regular" there.
- **The contrast check sees what the learner sees.** It follows the order the player paints in: a text's own fill, shapes inside groups, layers over the slide, hidden panels and stacked backgrounds all count, and text over a picture is left alone instead of reported. It also checks words coloured inside a text, not just the text's main colour.

### Security

- Hardening for 0.2.2. Importing a Storyline, Rise or SCORM file, and installing a theme pack, take a bounded amount of time and memory whatever the file holds.
- An organisation can keep 50 theme packs of its own, 16 MB together, and they count towards its storage.
- What an object's states add is checked like the rest of the course, and counts towards how much a slide and a course may draw.
- `slide_picture` talks to the browser it opens over a private connection, so no other program on the computer can use that browser, and it refuses slides whose pictures are too large to draw together.
- A long glossary no longer slows the player down. A text marks up to 100 terms, and a definition of more than 500 characters is shortened in its tooltip and whole when the term is pressed.
- What a slide holds is weighed as well as its objects counted, with every component copy expanded: texts, drawings, states, embeds and everything else. The limit is far above real slides: the heaviest in our sample imports uses about 2% of it. Values of variables add at most 10,000 characters to one text, and at most 40 objects on a slide may blur what is behind them. In the library, a course whose first slide is too heavy shows its first letter.
- An SVG drawing is read the way a browser reads it, and one that shows its own parts again thousands of times, or uses filters on hundreds of them, is refused when it is added, imported or drawn by `slide_picture`. Drawings exported from Illustrator and Inkscape are not affected.
- Slides with many objects and many animations no longer slow the player and the library down, and audio players shown on a slide count towards what it may hold.
- Courses with many slides on one question pool, and Check Spelling on very long texts, no longer slow the player and the studio down. Check Spelling lists up to 1,000 words at a time.

## [0.2.1] - 2026-12-03

Storyline courses import far more faithfully (motion paths, hotspots, animations, shapes, triggers, fonts and colours), course cards show their first slide, and fixes from 0.2.0.

### Added

- **Course cards show the first slide.** In the library, each course's card shows its first slide, as the slide list draws it, instead of the title's first letter, so courses are easier to tell apart. The server has a new `GET …/courses/{course}/cover` route that returns the course with only its first slide (#49).
- **Motion paths from Storyline now import and play.** A "Move [object] along [path]" trigger runs the path when the learner clicks (or whatever event you chose), and "when the animation completes" triggers run when it arrives. Line and curved (custom) paths keep their duration, easing, "Run backwards", "Turn to follow the path" and Relative Start Point (each move carries on from where the object is now). A path nothing triggers plays on the slide's timeline at its own start. In the editor, a motion path has a "Wait for a trigger" option, and triggers can "Move an object along its path" and react when "An object finishes moving along its path". Course format 1.4.0; older courses open unchanged.

- **Storyline hotspots now import.** Rectangular and oval hotspots come over as invisible clickable areas that keep their triggers; the editor outlines them in blue so you can find them, and learners never see them.
- **Storyline animations carry over far more often.** Fly in and out keep their direction, and spin, grow and turn, grow and shrink, shape, grow emphasis and shake emphasis map to the closest SCORMCraft effect. New effects: "Fly out to left/right/top/bottom", "Spin in" and "Spin out". Course format 1.5.0; older courses open unchanged.
- **More Storyline shapes import:** stars, parallelograms, trapezoids, diamonds, pentagons, hexagons, octagons, plus signs, chevrons, round-same-side-corner rectangles and callouts (with their tails). Sliders keep their variable, range and step, and characters import as pictures when their image is in the file.
- **More Storyline triggers now import and play.** Layer start and layer timeline triggers, "when an object changes state" (including a slide's list of watched objects), hover, slider moves and variable changes, conditions that compare two variables or check an object's state, and "minus" all come over. Triggers on the player's Next and Previous buttons carry over too, and ones that only say "go to the next/previous slide" are left to the player. "Show a slide in a lightbox" plays that slide with a Close button (Escape works too), and "Restart the course" resets variables and starts again from the first slide. The editor can show and edit all of these. Course format 1.5.0; older courses open unchanged.

### Fixed

- **The ribbon and side panes sit above the canvas** (#27). Objects that run off the slide were already clipped, but their hit areas shared the page's stacking order with the toolbar and panes, so accessibility checkers saw them covering buttons such as Review and Play from this slide. The canvas's own menus and popovers still open on top, and a pane's dialog still covers the ribbon.
- **Menus no longer freeze the studio in the browser.** Opening the Account menu or a ribbon menu placed it with script the server's security policy refuses, which stopped the studio (moving to another page then did nothing). Menus are now placed through the page directly, and the check that keeps such script out of the browser studio now covers the file this slipped into. Course cards' slide pictures also no longer let their buttons take focus inside the card.
- **Uploads must be what their type says.** The server and the in-browser studio check that an uploaded picture, sound, video, font, PDF or caption file really starts like one, and refuse it if it doesn't, so nothing else can be kept in the asset library under a media type (#55). The AI-assistant tools already did this; all three now share one check.
- **The eye buttons say what they do.** A layer's eye only shows or hides it while you edit (learners see a layer when a trigger shows it), which imported layers made look like "hidden"; an object's eye says whether it's shown when the slide plays.
- **SCORM packages published from Storyline say what to do.** Their slides are drawn by Storyline's own player, which SCORMCraft doesn't run, so instead of a broken embedded page and a list of "Couldn't keep … .js" errors, the import keeps the package's pictures, video and audio and says to import the original `.story` file.
- **Big Storyline files import.** The desktop app imports Storyline files, SCORM packages and PowerPoint decks up to 1 GB (it was 100 MB), so video-heavy courses come in; a file over the limit says what the limit is instead of "Failed to buffer the request body: length limit exceeded". The browser version takes up to 200 MB and says the desktop app takes more. A self-hosted server keeps its 100 MB default and can raise it with `SCORMCRAFT_MAX_IMPORT_MB`.
- **Storyline imports look much more like the original.** The master's colours and fonts become the course theme (its colours are in the palette, and colours Storyline takes from the theme follow it), so new objects match the imported ones.
- **Storyline colours that are a darker, lighter or tinted version of a theme colour** now come over as that colour instead of the plain theme colour.
- **Cropped Storyline pictures show the right part of the picture,** and mirrored pictures are flipped, so highlights and hotspots drawn over them line up again. Pictures can now carry a crop (course format 1.5.0; older courses open unchanged).
- **Storyline layers take their own layout's colours, fonts and objects** instead of the slide's, and a layout that shows its master's objects now shows them. A layout with no background colour uses its master's.
- **Storyline fonts SCORMCraft doesn't ship are shown in the closest open font** (Century Gothic as Montserrat, Myriad Pro as Source Sans, Arial as Roboto ...), keeping their name, weight and italics; the import notes list what was replaced and what has no replacement.
- **Storyline buttons keep their corner rounding** (pill and rounded styles) and the border colour of their hover, down, selected, visited and disabled states.
- **Storyline markers keep where their label sits and their icon.**
- **Storyline imports keep more of what the course shows.** Text, buttons and shapes look as they do in Storyline: no extra space between paragraphs, words that don't set a colour take the shape's text colour, icon-only buttons show their icon, button labels keep the room left for a picture and their bold, shapes copied from others say what their own Normal state says, words left unaligned are centred in shapes, numbered lists keep their numbers, text too big for a resize-to-fit box is brought down, and gradient fills come across.
- **More of a Storyline course works as it should.** A pasted YouTube or Vimeo video plays (it was skipped), layers hide the others unless they say not to, a layout's own triggers run (so results markers change), objects on a layout look like their Normal state, and a state that draws an icon over its object shows the icon's colour.
- **More imported Storyline slides look and work as they did.** Upright and sloping lines show (they were a dot), a picture inside a group is no longer hidden behind the group's background, speech bubbles and stars that hold text keep their outline, and a click on something inside a group also runs the group's own click triggers.
- **Storyline states drawn as a picture show the picture.** A menu tile whose Hover state is a photo now shows the photo (it turned a flat colour). In the editor the state lists it as "Picture", which you can switch off. Other objects a state adds on top (a caption band over the photo) still don't come across.
- **Layers show on phones.** On a slide laid out for a phone, a layer a trigger showed kept the stage's positions, so feedback placed on its right half was cut off and it looked as if nothing happened. A layer built in flow layout now reflows like the slide, and any other layer is drawn whole at the phone's width.
- **The Slide Show takes the keyboard straight away.** Escape ends it and the arrow keys move between slides without clicking into it first; Escape that closes a lightbox or dialog layer in the course no longer ends the whole show too.
- **Theme-coloured shapes keep their fill when animated.** A fill or border from the course theme vanished the first time the player animated its block.
- **PowerPoint imports keep text and crops.** Words that don't fit their box run on past it as in PowerPoint, instead of being cut off, and rotated or flipped pictures keep their crop.

- **A component can no longer contain itself, and very large slides are refused with a clear message.** A component that holds an instance of itself (directly, or through other components), components nested more than four levels deep, and a slide that would draw more than 10,000 objects once its master and components are counted are refused when a course is saved or opened, naming the component or slide. A course stored earlier that breaks these rules still opens and draws without the parts it can't afford.

### Removed

- **Self-hosted server: hosted libSQL (Turso) databases.** The optional `--features remote` build is gone; `SCORMCRAFT_DB` is a SQLite file path. Its client carried an outdated TLS stack with published advisories, and no release ever included it. The desktop app is unaffected.

### Security

- Hardening for 0.2.1: course cards load a small, bounded picture of the first slide, and showing a layer no longer copies it.
- Hardening for 0.2.1: the slide list draws thumbnails as you scroll, so long courses open faster; a course is checked in one pass and may draw at most 60,000 objects in all; export and review copies check the course first.
- Hardening for 0.2.1: Story View draws slides as they scroll into view and not at all while zoomed far out; slides too large to preview show as a placeholder in the slide list and Story View (they still open normally); a SCORM package imports at most 1,000 slides and parses each page once, so a package with thousands of items cannot slow the server; large checks wait for a free slot instead of all running at once.
- Dependency updates: the server no longer carries an older rustls, webpki or SQL parser.
- Imports are bounded: a small Storyline, PowerPoint or SCORM file can no longer make the server do or store far more than its size suggests (expanded size, layouts copied onto many slides, media matching and the converted course are all capped), and imported media must match their file type. Course cards in the library, and a saved lightbox position or heavy trigger chain in the player (including many object-state checks on a large slide), are bounded too.

## [0.2.0] - 2026-12-02

Build courses by asking an AI assistant, readable text in every design and theme, and fixes from the first launch.

### Added

- **Build courses with an AI assistant.** `scormcraft mcp` is a Model Context Protocol server for Claude Desktop, Claude Code and other assistants. It creates courses and adds slides from their words (laid out by SCORMCraft's designs in the course theme), quizzes, layers, triggers, variables and object states, pictures and theme packs; checks accessibility; imports Storyline, PowerPoint and SCORM; exports for an LMS and checks the zip is ready to upload (to SCORM Cloud or any LMS); and makes review copies and packages for File > Import course. A change is saved only when the course validates. Setup is in [docs/mcp.md](docs/mcp.md).
- **AI assistants work on the courses in the app.** Turn it on in **AI assistants…** (the course library's … menu, or File > Settings); the dialog shows the setup for Claude Desktop and Claude Code, ready to copy. The app program answers `SCORMCraft mcp` itself, so nothing else needs installing. An assistant's changes appear in the open editor within a second, each one undoable with ⌘Z and kept in the course's history; if you have unsaved edits, the editor says so instead of replacing either.

### Fixed

- Slide designs keep text readable in every theme: a pale accent label on white, or light text on a dark theme's orange badge, switches to a colour that passes WCAG AA. Across all 16 designs and the built-in themes, the accessibility check now finds no contrast problems.
- The accessibility check no longer reports text in a row, column or grid as sitting on a neighbouring divider.
- Menus inside panels (Triggers > Quick add) open fully on screen instead of being cut off.
- A slide design no longer shrinks a button with a short label ("Start") to a sliver.
- Try in your browser: phones and small touch screens get a short note instead of a studio they can't use (and don't download it), with "Try it anyway"; long videos can be seeked before they have fully loaded.
- Voiceover: the desktop app and the browser version said to configure a server. They now say plainly that generated voices aren't included yet and that a recording can be uploaded instead.

### Security

- **The connection for AI assistants is off until you turn it on.** It listens on your computer only, behind a fresh key that only your user account can read, and refuses requests from web pages. Assistants can't delete courses, reach your account, manage members or make review links, and a save based on an out-of-date copy is refused.
- **AI assistant tools are careful with your files.** They only write course files and zips, never into hidden folders or over other kinds of file; they read pictures, sound, video and fonts only when the file really is one; and they don't add web addresses that a learner's browser would load by itself, or embedded HTML.
- **rustix upgraded to 1.1.6.**

## [0.1.0] - 2026-12-01

The first public release of SCORMCraft, the free, open-source eLearning authoring tool that grew out of the project
formerly called Podium. Build interactive courses on a design-tool canvas, bring in your Storyline, PowerPoint and SCORM
content, and publish to any LMS. Courses are stored in an open format, so they stay yours.

### Added

- Help > About SCORMCraft: the version, the website, GitHub, license and what's new, and a "Thank you" list of everyone who has contributed. The list is read from the project's git history when the app is built (authors only, bots left out, each person once, names and GitHub logins only). Open it from the Classic ribbon's Help tab or the More menu.
- **App skins.** Appearance (in the library's more (…) menu, the editor's More menu and File > Settings) changes how SCORMCraft itself looks, with live previews: Classic (the default: light grey chrome, a white ribbon and a blue accent, laid out like an Office app: a title bar with quick access (save, undo, redo), a blue File button that opens the File page, tabs for Home, Insert, Slides, Design, Transitions, Animations, View and Help, a Format tab that appears when something is selected, a slide rail on the left, notes and timeline under the slide, and a docked side panel with Triggers and Properties in sections that fold; narrow windows shrink the ribbon to icons), Workshop (the SCORMCraft look), Night Gum (dark), Studio and High Contrast (black and white, AAA, heavy focus ring). Choose the layout (ribbon or floating toolbar), edit colours, corner radius and font, undo your changes, save your own skin, and import or export `.scormskin` files (kept in Documents/SCORMCraft/Skins on the desktop app). Skin files are checked value by value: only plain colours, pixel sizes and font names are accepted, so a skin can't load or run anything. Slide content and course themes are not affected.
- A welcome screen for an empty library, with the koala and three ways to start: New course, the bundled Workplace Safety example, or Import course. Courses are cards (title, slide count, "Edited 2 days ago") with a menu to rename or delete; deleting asks in a dialog and is permanent. With two or more courses there is search and sort. Import theme moved into a header menu.
- **Automatic updates (desktop).** SCORMCraft checks for a new version shortly after it starts and once a day while it's open,
  downloads it in the background and offers "SCORMCraft X.Y.Z is ready - Restart to update", with what's new and Later. Every
  update is signed (Ed25519) and checked against a key built into the app before anything is installed; anything that
  doesn't verify is refused. The only requests are for the release's `latest.json` and the update file, both from this
  project's GitHub releases; nothing about you is sent. Turn it off with Updates > "Check for updates automatically", or
  check by hand with "Check for updates...". The Mac app, the Windows installer and the Linux AppImage update themselves;
  a `.deb` install tells you a new version is available and points to the download.
- **No sign-in on the desktop app.** SCORMCraft opens straight to your courses: no account, password or organisation to set
  up. Existing courses are kept; accounts, teams and invitations stay in the self-hosted server.
- **Review without accounts (desktop).** "Share for review…" saves a copy of your course, as a zip or a folder, that a
  reviewer opens in any browser: they enter their name, comment on slides (or a spot on one), and send you back a small
  comments file. "Import review comments…" puts those comments on the right slides in the Review pane. Nothing goes over
  the internet, and importing the same file twice doesn't duplicate anything. The self-hosted server keeps its review
  links.
- **A design-tool canvas for courses.** Slides, scenes, text, shapes, images, audio and video, with an outline, an
  inspector, undo and redo, autosave and a live preview.
- **Triggers, layers, states and variables.** Interactions are written as plain sentences ("jump to slide Results when
  the user clicks Submit"), with conditions, a variables manager, layers for pop-ups and feedback, and states such as
  hover, visited and selected.
- **Quizzes.** Question slides that are graded or kept as knowledge checks, with feedback and results, reported to the LMS.
- **Timeline and animation.** A timeline with cue points for every object, entrance and emphasis effects, motion paths
  and slide transitions. Animations follow the learner's reduced-motion setting.
- **Voiceover.** Generate narration from your slide text with a built-in speech engine, with synced playback.
- **Theme packs.** Restyle a whole course from a `.scormcrafttheme` file: a public, documented format with a starter pack
  and a checker (`scormcraft theme check`, `scormcraft theme pack`).
- **Storyline import.** Open a `.story` file and keep scenes, slides, text, fonts, audio, layers, states, triggers and
  quizzes, with a report of anything that changed.
- **PowerPoint import.** Bring in a `.pptx` deck as an editable course.
- **SCORM package import.** Open an existing SCORM package and get an editable course back.
- **SCORM 1.2 and SCORM 2004 export,** plus xAPI and plain HTML, with the web player built in so exported packages run on
  their own.
- **An open JSON course format** with a published schema, and a **REST API** (described in an OpenAPI file) for the same
  things the studio does.
- **Teams and review.** Organisations with owner, admin, contributor, reviewer and viewer roles, invitations by email,
  and review links so people can comment without an account.
- **Accessibility.** Pages and the player are checked against WCAG 2.2 AA, and exported courses name their language.
- **Desktop apps for Mac, Windows and Linux,** with your work kept in the system's app-data folder.

### Changed
- **Renamed from Podium to SCORMCraft.** The program, the command line, the file names and the app icon are now
  SCORMCraft's.
- **MIT licensed.** The source is open under the MIT license; bundled fonts are listed in NOTICE.
- **Your data moves with you.** The first time the new app starts, an existing Podium data folder and `podium.db`
  (with its side files) are moved to the SCORMCraft names.
- **Settings are `SCORMCRAFT_*` environment variables.** The old `PODIUM_*` names are still read when the new name is
  not set.
- **`.scormcrafttheme` is the theme pack extension.** Old `.podiumtheme` files are still accepted.
- **No avatar menu on the desktop app.** The editor and the course list no longer show a user menu or an organisation
  name there; Assets is a plain link. The web studio keeps its Account, Team and Sign out menu.
- **Self-hosted sign-up is invite-only by default.** The first account becomes the owner; after that, people join by
  invitation, and only owners and admins can invite. Set `SCORMCRAFT_SIGNUP=open` to let anyone create an account. The
  desktop app has no sign-in at all.
- **Revision history is kept, not hoarded.** Each course keeps its newest 100 saves, the last save of each day for 90
  days, and any revision a live review points at; older ones are pruned. `SCORMCRAFT_REVISIONS_KEEP` and
  `SCORMCRAFT_REVISIONS_DAILY_DAYS` change it (`0` keeps everything).
- **Self-hosted limits.** A 10 GB storage quota per organisation (`SCORMCRAFT_STORAGE_QUOTA_GB`), upload rate limits,
  request timeouts and connection caps are built in. See "Running a public server" in docs/development.md (4 GB RAM
  minimum; a reverse proxy is recommended).
- **You will be signed out once.** Sessions are signed with the new name, so everyone signs in again after updating.

### Removed
- **Billing.** SCORMCraft is free, so there are no plans, trials, seats or payments anywhere: the Billing page, the
  "choose a plan" notices, the server's `/billing` routes and Stripe webhook, and the `STRIPE_SECRET_KEY`,
  `STRIPE_WEBHOOK_SECRET` and `SCORMCRAFT_TRIAL_DAYS` settings are gone, and no organisation is ever read-only for lack
  of a plan. Existing databases are left as they are.

### Security
- **Sign-in is rate limited.** Repeated wrong passwords, sign-up attempts and course checks are slowed down per account
  and per address, so passwords cannot be guessed in bulk and the server cannot be used to burn CPU.
- **Security headers and a content security policy** are sent with every response from the server.
- **Uploads are streamed to disk with a size limit** (100 MiB by default, `SCORMCRAFT_MAX_UPLOAD_MB`), so a large upload
  no longer fills memory.
- **Embed blocks are sandboxed.** Custom HTML in an embed runs only in published players, never in the studio, and cannot
  open connections or submit forms.
- **Session cookies are `Secure` by default,** so browsers send them only over HTTPS. The server warns if you turn this
  off on a public address.
- **Media is no longer cached as unchangeable.** Files are revalidated, so a replaced file shows up.
- **The last owner of an organisation cannot be removed or demoted,** and new accounts always belong to an organisation.
- **Course ids are private to each organisation,** so one organisation can no longer learn whether another has a course.
- **Invitations are single-use links.** Each link carries a random token that is stored hashed, works once for the
  invited address, and stops working when withdrawn, replaced or expired. Inviting someone reveals nothing about whether
  they already have an account.
- **Email sending is limited** per person, per organisation and per recipient, so open sign-up cannot be used to send spam.
- **Imports are rate limited** and only a few unpack at a time, so large imports cannot overwhelm a server.
- **Review links reach only their course's media,** not the rest of the organisation's files.
- **Review-link tokens are redacted from server logs.**
- **Variable values are escaped in exported packages,** including inside links, so a value cannot change how a page is
  built.
- **Imports are bounded.** Storyline, PowerPoint, SCORM, theme-pack and JSON imports limit how deeply a file nests,
  how much it expands and how large it is, refuse XML entity declarations, and say clearly why a file was refused.
  Conversion runs off the server's request threads.
- **Exports and review media are fast on any course,** however many media references it has.
- **Runaway triggers stop.** A chain of triggers that keeps feeding itself is stopped after 1,000 actions; the player
  says so, and File > Info lists the slides affected.
- **The server resists slow and greedy clients:** header, body and write timeouts, a minimum request rate, and
  connection caps overall and per address.
- **The storage quota holds under simultaneous uploads.**
- **Review comments and names are cleaned** of control and invisible direction-changing characters, on review links
  and on imported review files alike; review files with impossible dates or too many reviewers are refused.
- **Expired sessions are forgotten,** and the rate limiter stays fast with many clients.
- **The updater is strict.** It accepts only plain version numbers and this project's release addresses, verifies every
  file's signature before installing, tidies up only files it created itself, and keeps memory use bounded.
- **Your desktop data folder is private to you** (folder `0700`, files `0600`, existing installs included).
- **Releases are reproducible and protected.** Builds use locked dependencies and actions pinned to exact commits, and
  the update signing key is only usable after the maintainer approves a release.
- **Dependency updates:** lettre, ammonia, url, cookie and related crates.
- **Dependencies were trimmed.** The default build leaves out an older optional network stack that had open advisories.
