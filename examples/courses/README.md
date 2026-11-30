# Sample courses

Three complete training courses in SCORMCraft's course format. Each has a short
training section you have to watch, then a 3-question exam. You pass with
80% or better.

| File | Course | Slides | Exam question types |
| --- | --- | --- | --- |
| `workplace-safety.json` | Workplace Safety Essentials | 12 | multiple choice, select-all (multiple response), true/false |
| `phishing-awareness.json` | Spotting Phishing Emails | 12 | multiple choice, true/false, fill in the blank |
| `customer-service.json` | Customer Service Basics | 12 | true/false, multiple choice, select-all (multiple response) |
| `hiking-safety.json` | Safety While Hiking | 18 | multiple choice, select-all, true/false. Written as content only (every text named by role) and laid out by the Trail Guide pack: apply another pack with layouts and every slide is laid out again |

Every course has the same shape: a title slide, "How this course works", five
short modules, exam instructions, three question slides and a results slide.
Content slides animate their parts in, and the look comes from the course
theme (Inter type, a dark title/exam/results treatment, light content slides
with card layouts, one accent colour per course).

The slides are built in flow layout: each is one root column holding rows,
columns and grids of cards, not blocks at fixed positions. So on a phone held
upright they reflow into a single scrolling column (see
[decision 0004](../../docs/decisions/0004-phone-reflow.md)). Their colours and
fonts are theme references (`var(--pd-accent)`, `var(--pd-font-heading)`), so
applying another theme or colourway restyles them. Decoration (the edge bar,
the circles on the dark slides) is freely positioned and stays put.

## How "you have to watch the course" is enforced

All of this is plain course data, read by the player engine. Nothing is
special-cased.

- **Linear navigation, no skipping.** `navigation.mode` is `linear` and
  `allowSkip` is `false`. Next is refused until the current slide is complete,
  and the menu only lets a learner revisit slides they have already seen.
- **Every training slide has a duration completion rule.** Each slide has
  `completionRule: { "type": "duration", "minimumMs": ... }` matching the
  length of its entrance animations (4 to 7 seconds). Next is refused
  until that time has passed on the slide.
- **The exam scene is locked.** The `Exam` scene has `locked: true`, so it
  only opens once every slide in `Training` is complete.
- **Question slides need an answer.** Each has the `allInteractions`
  completion rule, so Next is refused until the question is answered.
  Learners can't go back into the exam, and each question allows one attempt
  (`scoring.maxAttempts: 1`).
- **Course completion** is the `allSlides` rule, so the course isn't complete
  until every slide, including the results slide, is complete.

## How the 80% pass works

- `scoring.passingScore` is `80`. The three questions are worth 10 points
  each, so the score is 0, 33, 67 or 100%. Reaching 80% means all three
  correct.
- All three question types used here (multiple choice, select-all, true/false,
  fill-in) are all-or-nothing, so there is no partial credit that could let a
  wrong answer through. (Matching and drag-drop give partial credit, so they
  are deliberately not used.)
- Once the learner reaches the results slide, the course is *completed* and
  `passed` is `true` only when the score is 80% or more. Otherwise `passed` is
  `false`, the results slide shows "Not passed", and the **Retry** button
  (up to 5 times) restarts the exam at question 1 with fresh attempts. The
  training does not need to be watched again.

## Use them

Check that a file is valid with the CLI:

```sh
cargo run -p scormcraft-cli -- validate examples/courses/*.json
```

Play one in the browser player: build `apps/player-web`, put the course
JSON next to the page as `course.json` (that is how exports ship), or load it
with `?course=<same-origin relative path>`.

The tests play all three through the real engine (watch, answer, fail, retry,
and every skip attempt):

```sh
cargo test -p scormcraft-player --test sample_courses
```

### A note on importing

The `scormcraft import` command and the studio's **Import Lectern file** button
convert *Lectern* JSON. They accept these files, but they re-mint ids and
reshape the theme's `questionChrome` for Lectern's format, which drops the
custom question styling (header gradient, option radius and selected fill).
Everything else survives. To keep the styling exactly as authored, load the
JSON directly (player or API) instead of going through the Lectern importer.
