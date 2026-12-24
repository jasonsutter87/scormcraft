# Several people in one course

On a SCORMCraft server, everyone who has the same course open sees the others:

- a badge for each person in the title bar, which says which slide they are on
  and goes to it when clicked;
- a mark on the thumbnail of the slide each person has open;
- their pointers on the slide you are both on.

A badge has a dashed edge when that person hasn't done anything for a minute.
Anyone who can open the course is shown, by the name on their account, and
only to others who can open it. Email addresses aren't sent, and nothing is
kept: it is gone when the last person closes the course.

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
with `hello`, `welcome`, `view`, `presence`, `cursor` and `typing` so far.
SCORMCraft differs from it in three ways, because its server knows who is
connected:

- ids of people, courses and slides are SCORMCraft's own, not ULIDs;
- a person's id and name come from their sign-in, whatever `hello` says;
- `welcome` also says which slide each person has open.

A pointer that has left the slide is a `cursor` with the gesture `away`.
The rules are in `crates/live`, which does no networking and is tested by itself.
