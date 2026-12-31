# SCORMCraft Embed

Run a course inside your own web app: in a dialog, as a card on a page, or full
screen. There is no LMS. Your app keeps the learner's place and gets the result.

It plays courses made with SCORMCraft and SCORM 1.2 and 2004 packages from other
tools (Storyline, Rise, Captivate and others). For those it does the LMS's part.

No dependencies and nothing to build.

## Set it up

**1. Put the courses on a site of their own**, such as `courses.example.com`. A
course is a folder: the export (SCORM or website), unzipped. (SCORMCraft's "For your
own app" export has all of this in place, with a page to try it.) Beside the folders
go the files from `frame/`:

```
courses.example.com/
  scormcraft-frame.html   scormcraft-frame.css   scormcraft-frame.js
  manifest.js   record.js   scorm.js
  fire-safety/        ← an unzipped course
  data-protection/
```

**2. Open one from your app:**

```js
import { openCourse } from '@scormcraft/embed';   // or './embed/index.js'

openCourse({
  frame: 'https://courses.example.com/scormcraft-frame.html',
  course: 'fire-safety/',
  title: 'Fire safety',
  learner: { id: user.id, name: user.name },
  load: () => api.get('/training/fire-safety'),
  save: (saved) => api.put('/training/fire-safety', saved),
  onClose: (result) => { if (result?.passed) showBadge(); },
});
```

`saved` is JSON. Keep it as it is, one for each learner and course, and give it
back in `load`, as an object. `load` may return nothing the first time. If it fails,
or returns something else, the course doesn't start, so that a new start never replaces a learner's place.

It isn't on npm yet: copy this folder into your project.

## Where it shows

| `show` | |
| --- | --- |
| `modal` | A dialog over your page. On a phone it fills the screen. |
| `inline` | In the element you give as `into`, which it fills. Give that a height. |
| `fullscreen` | Over the whole window. |

`size: { width: 400, height: 850 }` gives the dialog another size, in pixels, such as
a phone's for a course of skill cards. It never grows past the window.

A dialog closes with its ✕, with Escape, or when the learner leaves the course
from inside (`closeOnExit: false` turns that off). The place is saved first.

## The result

```js
{ completed: true, passed: true, score: 92, seconds: 312, attempt: 1, retake: false, firstTry: false,
  best: { attempt: 1, completed: true, passed: true, score: 92 } }
```

- `passed` and `score` are `null` when the course has nothing to pass or score.
- `firstTry` is whether every question was answered right at once, in the first
  attempt. Only SCORMCraft courses tell; for others it is `null`.
- `retake: true` in the options starts over, as the next `attempt`. All but `best`
  is then about the new attempt, from the moment it opens. For whether someone
  ever passed, look at `best`.
- What a learner has achieved in an attempt isn't taken back when they look again.

You get it from `onProgress` (each change), `onComplete` (once, when it is first
completed), `onClose`, the `closed` promise, and from `resultOf(saved)` without
opening the course.

**The result comes from the learner's browser and from the package**, as in any
SCORM course. Someone who knows how can send another, `attempt` and `firstTry`
included. Don't let anything of real worth hang on it alone.

## Safety

A package is a set of someone's scripts. On a site of its own it can't read or
change your app, and it can't take your page elsewhere (it can open a new tab). On the same
address as your app it can do all that your app can, so `openCourse` refuses that
unless you give it `sameOrigin: true`. Do so only with packages you trust as much
as your own code.

- Cookies set for all of `example.com` also go to `courses.example.com`. For
  packages from people you don't know, use another domain altogether.
- Give all the courses' files the header `Content-Security-Policy:
  frame-ancestors https://app.example.com`, so that no other site can show them.
  You can also name your app's address in the `scormcraft-hosts` tag of
  `scormcraft-frame.html`.
- Courses on one site can reach each other's stored data. For packages from
  people who don't trust each other, use a site for each.
- A package can send your page `message` events. If you listen to those yourself,
  check their `origin`.
- Leave out of `learner` what a package needn't know.
- Check what comes to your `save` address like any other request: who sends it,
  and how large it is.

If your app has a `Content-Security-Policy`, allow the courses' site in
`frame-src`.

## In Rust

`crates/embed` in the same repository is for the back end:

```rust
let package = scormcraft_embed::Package::open(&zip, 500 * 1024 * 1024)?;   // files to serve
for (name, mime, text) in scormcraft_embed::FRAME { /* serve beside the courses */ }
let result = scormcraft_embed::Saved::from_json(&body)?.result();
```

## What it doesn't do

- SCORM 2004's sequencing rules. The parts of a course are listed in order, and
  the learner can open any of them.
- AICC, xAPI and cmi5 packages. Export for SCORM or as a website.

## Work on it

`npm test` here tests the SCORM part. `e2e/tests/embed.spec.ts` tests it all in
a browser.
