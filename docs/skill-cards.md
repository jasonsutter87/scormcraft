# Skill cards

A lesson of a few minutes in a phone's shape, to show inside an app: a hook, a few cards to
read, and a short quiz that explains each answer.

**New skill cards**, above your courses, makes one to change. Or write the lesson as JSON and
bring it in with **Import course**; an AI assistant can with `course_import`. It becomes an
ordinary course, 400 by 720, to edit like any other.

## The lesson

```json
{
  "title": "Strong passwords",
  "language": "en",
  "hook": { "mark": "🔑", "title": "Would yours last a minute?", "text": "Three cards, then a question." },
  "cards": [
    { "mark": "📏", "title": "Long beats clever", "text": "Four ordinary words are harder to guess." }
  ],
  "quiz": [
    { "question": "A long phrase is safer.", "answer": true, "explanation": "Length does more than signs." },
    { "question": "Who remembers the rest?", "options": ["You", "A password manager"], "answer": 1 }
  ],
  "passingScore": 70
}
```

| | |
| --- | --- |
| `title` | Needed. |
| `language` | `en` if left out. |
| `hook`, `cards` | Each has a `title`, and may have a `text` and a `mark`: an emoji or a few letters, shown large. 1 to 50 cards. |
| `quiz` | May be left out; then nothing is scored. |
| `answer` | `true` or `false` for a question without `options`. Otherwise the option's place, from 0, or its exact words. |
| `explanation` | Shown after answering, right or wrong. |
| `passingScore` | Percent, 70 if left out. |

A name that isn't in this list is an error, so that a typing mistake doesn't go unseen.

## In your app

**File › Export › For your own app (embed)** makes a zip with the course, the scripts that open
it, and `example.html`, which shows them working. Put the folder on any web server to try it.
[sdk/embed](../sdk/embed/README.md) describes the options; the example gives the dialog the
cards' shape with `size`.
