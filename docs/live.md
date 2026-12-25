# Several people in one course

On a SCORMCraft server, everyone who has the same course open sees the others:

- a badge for each person in the title bar, which says which slide they are on
  and goes to it when clicked;
- a mark on the thumbnail of the slide each person has open;
- their pointers on the slide you are both on.

A badge has a dashed edge when that person hasn't done anything for a minute.
Anyone who can open the course is shown, by the name on their account, and
only to others who can open it. Email addresses aren't sent, and nothing about
who was there is kept.

## Editing together

What anyone changes shows in the others' windows at once. Two people can work
on one slide, each on something else.

- **What you select is yours for the moment.** The others see a frame in your
  colour with your name on it, and can't change, move or delete it, or the
  slide it is on. It is free again when you select something else, close the
  course, or do nothing for a minute.
- **A change with a mistake in it stays in your window** until you put it right,
  as the course couldn't be saved with it. The others go on working and saving.
- **Undo takes back your own changes only**, and leaves the others' alone.
- **Everyone's changes are saved together**, by whichever window pauses first.
  A window that closes before saving loses nothing the others have received.
- **If the connection drops**, go on working. When it is back, your changes and
  the others' are put together. After 15 seconds without it, the studio saves
  by itself as it does for one person.
- **If a program or an older window saves the course** meanwhile, your unsaved
  changes are put on top of what it saved. Only if both changed the same thing
  are you asked to reload, as before.

People who can view a course but not edit it see the changes come in.

## Chat, and asking someone to look

While someone else is in the course, a chat button shows beside the badges.
Everyone in the course reads the chat, whatever their role.

Under the messages is everyone who is here, each with a **Look at slide**
button. It asks that person to look at the slide you are on, with what you have
written as the message. They get a note with a button that takes them there. The
others see the request in the chat.

Someone who comes later sees the last 100 messages. When everyone has closed
the course, or the server restarts, the chat is gone. What should stay belongs
in review comments.

The desktop app and the studio at tryscormcraft.com/try have one author, so
none of this shows there.

## Running a server

The studio connects to `/api/v1/tenants/{tenant}/courses/{course}/live` with a
WebSocket. Behind a reverse proxy:

- The proxy must pass WebSockets on. Caddy does by itself; nginx needs
  `proxy_http_version 1.1` and the `Upgrade` and `Connection` headers.
- The server only accepts a connection from its own pages. It compares the
  page's address with the `Host` header and with `SCORMCRAFT_PUBLIC_URL`, so
  one of the two must be the address people use.

Without the WebSocket the studio works as before, but shows nobody else.

Everyone in a course must be on the same server process. A course takes up to
50 people at once.

## The protocol

The messages are those of partyparrot, version 1: JSON text in one envelope,
with `hello`, `welcome`, `view`, `presence`, `cursor`, `typing`, `grab`,
`release`, `lock-state` and `chat` so far.
SCORMCraft differs from the protocol in three ways, because its server knows who is
connected:

- ids of people, courses and slides are SCORMCraft's own, not ULIDs;
- a person's id and name come from their sign-in, whatever `hello` says. The
  name is cut at 60 characters, and has a number if someone here has the same;
- `welcome` also says which slide each person has open.

A pointer that has left the slide is a `cursor` with the gesture `away`.
A lock names a block, layer, slide or scene by its id, or a part of the course
as `course/theme`. It lasts 5 seconds unless asked for again. Locks keep
authors out of each other's way; they protect nothing, as every author may
change the whole course. The server knows no more of it than what an `edit`
names, so it is the studio that keeps someone from deleting a slide with
something on it that another holds.

Edits are SCORMCraft's own addition:

- `edit` carries an `id` and a `patch`: only the properties that changed
  (`crates/edit/src/patch.rs`). The server gives each a number (`seq`) and
  passes it on; every window puts them on the course in that order.
- `placed` answers the sender with the number, or with the `holder` of what the
  edit would have changed.
- `saved` says which revision has the edits up to which number, and the `digest`
  of what was saved. A window that makes something else of those edits reads the
  course again, and puts its author's unsaved work on it.
- `hello` gives the `revision` the window has, and the edits since then, so
  that nothing is lost if the server was restarted. If they are more than it
  takes, `welcome` says `stale`, and the window puts them on the saved course.
- An edit has at most 2,000 changes, and a window sends at most 12 a second.
  The studio saves a larger change without the others, who read the course again.
- An edit that gives no course, or one that couldn't be saved (over 15 MB, too), is passed over
  by every window. The server doesn't look into edits.

A save made together sends the header `x-scormcraft-live: log:seq`. A save
without it begins a new record, and every window puts its unsaved edits on that.

A `chat` has two additions: with a `slide` it asks to look at that slide, and
`to` says who is asked (everyone, without it). The server adds the sender's
`name`, and sends the message to the sender as well. The protocol's own `nudge`
changes one property of something, so it isn't used for this.

The rules are in `crates/live`, which does no networking and is tested by itself.
