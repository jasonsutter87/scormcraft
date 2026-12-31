# Live training

A trainer takes a class through a course: everyone has it open in their own
browser, and their slides follow the trainer's. It needs a SCORMCraft server
the learners can reach, and a course that is shared by link.

## Start a session

1. In the studio, open File › Export and share the course by link, if it isn't
   yet. The class gets the published version.
2. Under **Live session**, press **Start a live session**. You get a eight-letter
   code, a link for the learners and one for yourself.
3. Press **Open your page and lead the session**. Your page is the course with
   a bar above it. It shows the code, so you can put it on a projector.

**Keep the address of your own page to yourself**: whoever has it leads the
session. You can open it on several devices, one to present and one to watch
the list, for example.

Authors, admins and owners can start sessions, up to five at a time each.

## Join

Learners go to `/join` on the server and type the code, or open the link. They
give a name, which the trainer sees and can show to the others on a leaderboard.
They need no account.

Learners who open the course from an LMS (see [lti.md](lti.md)) while a session
of it is on are asked whether they want to join, and go by the name the LMS
gave. What they do still counts in the LMS.

## Lead

- **Learners are where you are.** When you change the slide, so do they. No rule
  of the course stops you or them: they come along even if they haven't
  finished a slide. On the slide, everyone does the interactions themselves.
- **The bar says how many are here**, and how many are done with your slide.
- **Let learners look around** lets go of them. The course's own rules apply
  again, and a button takes them to your slide. **Bring everyone back** does
  that for all.
- **Learners** lists who is here and which slide each is on. You can take
  someone out, and stop others from joining. Someone who came from an LMS and was
  taken out can't come back to this session. Someone who typed the code can, under a
  new name: stop others from joining as well.
- **End the session** ends it for everyone. Learners can carry on by themselves.

A learner whose connection drops goes on where they were, and is the same person
in the list when it is back. If yours drops, the learners can move by
themselves until you are back, and then they are where you are again.

## Questions

When you go to a slide with one question on it, the class answers it together.

1. Everyone answers on their own screen, once. The bar counts the answers.
   Learners aren't told yet whether they are right.
2. **Show results** closes the question and shows everyone a chart of who picked
   what, with the right answer marked. Each learner now sees the feedback you
   wrote, and the answer counts toward their score, in an LMS too.
3. **Show the leaderboard** adds who was first with the right answer, and the ten
   learners with the most right answers in this session, the quickest first where
   that is equal. Until you press it, nobody's name is shown.

If you go on without showing the results, the answers still count. Someone who
hasn't answered by then can't any more, unless you let learners look around: then
they answer as the course allows by itself.

Slides with several questions, and drag-and-drops or hotspots built on the slide
itself, aren't answered together. Everyone does those on their own. Questions
with nothing to pick, such as filling in a blank, have no bars in the chart.

A question that the course draws at random is the same for everyone, except for
learners whose LMS kept an earlier visit.

Each learner's own browser works out whether their answer is right. Someone who
knows how can claim to be right, see the answers beforehand, or join a second time
under another name, so don't give prizes away on it.

## Teams

A team works on one slide together, each on their own screen: a drag-and-drop,
a scenario, a hunt for hotspots, or a question.

1. Go to the slide, press **Make teams**, and say about how many people a team
   has. Whoever is there is divided, and the slide begins afresh for everyone.
   Those who join later go to the smallest team.
2. What one does, all of the team see: clicks, answers, what they drag, and going
   to another slide, if the scenario leads there.
3. **A piece someone is moving is theirs.** The others see their name on it, and
   can't take it until it is let go of, or after 15 seconds.
4. One answer is the whole team's. It counts toward the score of each of them.
5. **End the teams**, or go to another slide, and the class is one again.

Teammates see each other's names. The trainer's list says who is in which team.
The course's own rules hold while a team works, and slides that depend on what
somebody did earlier in the course can look different for that person. Nobody can
be taken to a slide that the course doesn't let them open yet.

A button that leaves the course or opens a web page does so only for whoever
pressed it, and one that starts the course over does nothing while there are
teams.

Choices ticked in a question show on the others' screens only once they are
submitted. A team can do about a thousand things on a slide; after that, nothing
moves until you make teams again.

## Good to know

- Up to 200 people can be in a session.
- A session ends half an hour after the trainer left, and after 12 hours at the
  latest. It also ends if the course is no longer shared, or if whoever started
  it may no longer publish.
- Nothing of a session is kept. A server that restarts ends its sessions.
- **A class behind one address**, as in an office or a school, needs more
  connections than the server allows. A learner's browser opens up to seven while
  the course loads, and keeps one. The server takes 64 from one address, enough for
  about nine who join at the same moment; others may not get in. Set
  `SCORMCRAFT_MAX_CONNECTIONS_PER_IP` to seven for each learner: 210 for a class of
  30. For more than 70 learners, raise `SCORMCRAFT_MAX_CONNECTIONS` (512) as well.
- **Behind a proxy**, WebSockets must be let through for `/play/` as well as
  for `/api/`.
