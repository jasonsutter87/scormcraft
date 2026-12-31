# JavaScript in a course

Most of what a course does needs no code: triggers, variables, states and
layers do it. For the rest an author can write JavaScript, in three places:

- **The course's** (More › JavaScript…): runs once, when the course starts.
  Functions it declares can be called from the other two.
- **A slide's** (the same dialog): runs each time the slide opens.
- **A trigger's**: the action *Run JavaScript*.

In the course's file these are `script` on the course, `script` on a slide,
and the action `{ "type": "runJavaScript", "code": "…" }`.

## What a script can call

| Call | What it does |
| --- | --- |
| `course.get('Name')` | What a variable holds |
| `course.set('Name', value)` | Change a variable; the value must be of its type |
| `course.show('Object')`, `course.hide('Object')` | Show or hide an object of this slide |
| `course.setState('Object', 'state')`, `course.state('Object')` | Change or read its state |
| `course.showLayer('Layer')`, `course.hideLayer('Layer')` | Show or hide a layer |
| `course.next()`, `course.previous()`, `course.goTo('Slide')` | Go to a slide |
| `course.lockNext()`, `course.unlockNext()` | Turn the Next button off and on |
| `course.slide` | The name of the slide |

Objects, layers, slides and variables go by the names the author gave them.
The learner's name comes from the LMS in a variable made for it (Variables ›
add a learner variable), which scripts read like any other. They can't set it,
nor the score.

Scripts from Storyline that only use `GetPlayer().GetVar` and `SetVar` work
as they are.

A script that changes a variable sets off the triggers that wait for it.
What it asks for happens when it has run; `course.get` and `course.state` give
the new value at once.

## Where it runs

Not in the course's page. A course may come from someone else, so its scripts
run in a worker, in a sandboxed frame with an origin of its own. There is no
`document` and no `window`, and scripts can't reach the page, the LMS, cookies,
storage, files or the internet. They can only make the calls above, and the
player checks each. A script is stopped when it keeps its thread busy for five
seconds without a pause, or when it is too busy to answer the player within a
moment for more than half of the last 30 seconds. After the third time, no more
scripts run until the course is opened again. Very short bursts of work, and
memory, aren't measured: like any web page, a course can use the computer while
it is open. Scripts may make 500 calls a second, a text they set may have
5,000 characters, and scripts that set each other off by way of triggers are
stopped after 50 rounds in a second.

In a course that knows the learner's name, variables are not filled in in the
addresses of links, so a click doesn't send the name to another site. The name
is still not a secret from the course: it can do something else for each name,
such as show a picture from another site, which then learns which one it was, or
keep the name in a variable of its own, which is saved with the learner's place.
Open courses from people you don't trust without giving them the learner's name.

That also means a script written to change the page (`document.querySelector`)
or to talk to the LMS or another site doesn't work here.

In the preview a script's mistake shows as a message on the slide. In a
published course it goes to the browser's console.

Scripts don't run in a video export. PowerPoint and Storyline exports leave
them out and say so in their report. Storyline import doesn't bring them in.
