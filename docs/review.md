# Review

Share a course with people outside the organisation, and collect what they
say about it on the slides it is about.

## For the course team

Open the course and choose **Review** in the top bar.

- **Reviewers** shares the course. Give a name and an email, then
  **Share for review**. Each reviewer gets their own link. The link shows
  the course as last saved, so editing after sharing doesn't move slides
  under their comments. To review a new version, share again.
  - The link is shown once, to copy. With email set up (below) it is also
    emailed to the reviewer.
  - **New link** replaces a lost link; the old one stops working.
    **Withdraw** ends a link early. Comments made through it stay.
  - A link works for 30 days unless the API is asked for another length
    (1 to 365).
  - Sharing needs a role that may publish: an author, admin or owner.
- **Comments** lists the threads, newest first, on this slide or on all of
  them. Choose a thread's slide name to go to that slide. A reviewer who
  pointed at a spot shows as a numbered pin on the canvas while the pane is
  open. **Reply** answers a thread, and the reviewer is emailed the reply.
  **Resolve** closes a thread, and **Reopen** opens it again.
  Members can also leave notes on a slide for the rest of the team.

The top bar's Review button counts new comments, and the course list shows
them on each course. Comments are fetched again every 30 seconds while a
course is open.

## For a reviewer

The link opens the course in the real player, with no account and no
sign-in. Every slide can be visited, in any order, so a reviewer can look
at the exam without passing what comes before it.

**Comments** opens a drawer. A comment is about the slide on screen.
**Point at the slide** pins it to a spot on the slide. Pinning isn't offered
while a phone shows the slide laid out as a scrolling page, because that
layout has no fixed spots. A reviewer sees their own threads and the team's
replies to them, but nobody else's.

## Email

Without an SMTP server nothing is sent. The server logs each email it would
have sent, by recipient and subject only, and the studio shows the link to
send by hand. To send email, start the server with:

| Variable | Example |
| --- | --- |
| `SCORMCRAFT_SMTP_URL` | `smtps://user:password@smtp.example.com:465`, or `smtp://user:password@smtp.example.com:587?tls=required` |
| `SCORMCRAFT_MAIL_FROM` | `SCORMCraft <scormcraft@example.com>` |
| `SCORMCRAFT_PUBLIC_URL` | `https://scormcraft.example.com`, the address people reach the server at, for links in email |

Who is emailed:

- **A new link, or a renewed one:** the reviewer, with the link.
- **A reviewer's comment or reply:** the course's builders. They are members
  who may edit and have saved the course or shared it for review, or the
  organisation's owners if there are none.
- **A member's reply to a reviewer's thread:** that reviewer, unless their
  link has been withdrawn or has expired. The email can't hold the link,
  because the server keeps only a hash of it, so it asks them to open the
  link they were sent.

## Security

- **The token is the credential.** The token in a review link is 256 random
  bits. The server stores only its SHA-256, the same as for sessions, and
  cuts it out of request logs.
- **Bad links:** a link that is unknown, expired or withdrawn is answered with
  `401`.
- **What a link reaches:** only the shared revision, its media and the
  reviewer's own threads.
- **Rate limit:** comments through one link are limited to 30 every 10
  minutes.
- **Referrer:** the page sends only its origin, never its path, so external
  media in a course never sees the token.

The API is in `apps/server/openapi.json` under the `review` tag. The data is in
migration 8 (`crates/store/src/db.rs`) and `crates/store/src/reviews.rs`.
