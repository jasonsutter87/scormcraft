# Connect an LMS with LTI 1.3

Learners open your published courses from a link in their LMS. The LMS signs
them in, so they need no SCORMCraft account, and this server keeps their place
for the next visit. Their score goes to the LMS's gradebook, and you can see who
in a class has finished.

It needs a SCORMCraft server that learners can reach over HTTPS, with
`SCORMCRAFT_PUBLIC_URL` set to its address. The desktop app can't do it.

Teachers can pick a course from inside the LMS, without copying a link.

> SCORMCraft has been tested with **Moodle 5.3** on one computer: opening a
> course, coming back to it, grades, the class list and picking a course. It has
> **not yet been tested with Canvas, Blackboard, Brightspace or Schoology**.
> The addresses given for Canvas and Schoology are from their developer
> documentation. The menu steps are partly from other tools' setup guides and
> may differ in your version; the addresses to swap are the same everywhere.

## In every LMS

1. In SCORMCraft, open **Account › LMS connections**, type a name and choose
   **Add an LMS**. Owners and admins can do this.
2. Give your LMS the three addresses shown:

   | SCORMCraft calls it | Your LMS may call it |
   | --- | --- |
   | Login initiation URL | OIDC login URL, initiate login URL, OIDC login init URL |
   | Redirect URL | Redirection URI, launch URL, callback |
   | Public keyset URL | JWK URL, keyset URL, JWKS |

   The addresses are this connection's own: each LMS you add has others. The
   keyset holds the public key SCORMCraft signs its requests to that LMS with,
   to send grades and read class lists.
3. Copy back what the LMS gives you: its issuer, a client ID, its
   authentication request URL, its public keyset URL and a deployment ID.
   For grades and class lists, also fill in its access token URL. Save, and the
   connection says **Ready**.
4. Publish a course under **File › Export › Share by link**, and copy its
   **Link for your LMS**. That is the address (target link URI, tool URL) of the
   link you make in the LMS, one for each course. If your LMS supports *Deep
   Linking*, teachers can pick the course from a list instead: see below.

## Picking a course from inside the LMS

This is *Deep Linking* (once *Content-Item*). Turn it on for the tool in your
LMS, with the **redirect URL** as the address it opens. When a teacher adds the
tool, SCORMCraft lists the organisation's published courses, and **Add** makes
the link. For a course with questions it also asks for a column in the
gradebook, out of 100.

- **Anyone the LMS lets add content** sees the titles of all your published
  courses. Learners are turned away.
- **The list is of courses published now.** If one is missing, publish it.
- **Choose within an hour**, or the LMS may refuse the choice.

## A Common Cartridge that links to the course

A cartridge brings a course into the LMS as plain pages and quizzes. Exported
from the server while the course is published and an LMS is connected, it also
starts with a link to the course itself, which opens as any other link here
does. The LMS finds the tool by the link's address, so connect SCORMCraft to
the LMS before importing. Such a link has no column in the gradebook.

## Grades and class lists

These are the *Advantage* services of LTI 1.3. They need the access token URL,
and the LMS has to allow them, by these names:

| For | Service | Scope |
| --- | --- | --- |
| Grades | Assignment and Grade Services | `https://purl.imsglobal.org/spec/lti-ags/scope/score` |
| Class lists | Names and Role Provisioning Services | `https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly` |

- **When a learner finishes**, their score out of 100 is sent. If they take the
  course again, the gradebook keeps their best. A course that scores nothing is
  sent as completed, without a score.
- **A teacher's own attempts** are never sent.
- **The link needs a column in the gradebook.** Picking the course from inside the
  LMS asks for one. For a link made by hand, make it an assignment or a graded
  activity in the LMS.
- **When the LMS can't be reached**, a grade is tried again for about four days.
  After that, saving the connection tries again.
- **To see a class**, open **Account › LMS connections** and choose the count
  beside it. The LMS's list is read each time and isn't kept here.
- **Scores come from the learner's browser**, as with SCORM. Someone who knows
  how can send a false one, so don't use them alone for a high-stakes exam.

## Canvas

1. As an account admin, add an **LTI key** under **Developer Keys**, by manual
   entry. Enter the redirect URL, the login initiation URL (*OpenID Connect
   Initiation URL*), and the keyset URL (*Public JWK URL*). The *Target Link
   URI* can be the link of any course. Turn the key on; its number is the
   **client ID**.
2. Install the app in the account or a course by that client ID. Its
   deployment ID is in the app's menu.
3. In SCORMCraft, for Canvas hosted by Instructure:
   - Issuer: `https://canvas.instructure.com`
   - Authentication request URL: `https://sso.canvaslms.com/api/lti/authorize_redirect`
   - Public keyset URL: `https://sso.canvaslms.com/api/lti/security/jwks`
   - Access token URL: your Canvas address, then `/login/oauth2/token`
4. For grades, turn on the two scopes above on the LTI key, and add the course
   as an **assignment** with the submission type *External Tool*.
5. To pick courses, give the key the placements *Assignment Selection* and *Link
   Selection*, with the message type `LtiDeepLinkingRequest`.

Canvas's beta and test sites use `sso.beta.` and `sso.test.` addresses.

## Moodle

1. As an administrator, go to **Site administration › Plugins › Activity
   modules › External tool › Manage tools** and choose **configure a tool
   manually**. Pick *LTI 1.3*, and *Keyset URL* as the public key type. Enter
   the three addresses, and a course link as the tool URL.
2. Save, then open **View configuration details** on the tool. It lists the
   platform ID (the issuer), client ID, deployment ID, public keyset URL and
   authentication request URL, and the access token URL.
3. For grades and class lists, allow **IMS LTI Assignment and Grade Services**
   and **IMS LTI Names and Role Provisioning** under the tool's services, and
   let it accept grades. The class list has names only if **Share launcher's
   name with tool** is *Always*.
4. To pick courses, tick **Supports Deep Linking (Content-Item Message)** and give
   the redirect URL as the content selection URL.

## Blackboard

1. Register an application in the developer portal with the three addresses.
   Its application ID is the **client ID**, and the portal shows the issuer,
   the authentication request URL and the public keyset URL.
2. In Learn, an administrator registers that client ID under **LTI Tool
   Providers › Register LTI 1.3/Advantage Tool**, which shows the deployment ID.

## Brightspace

1. In **Manage Extensibility › LTI Advantage**, register a tool (*Standard*)
   with the three addresses. Brightspace shows the client ID, issuer (your
   site's address), OpenID Connect authentication endpoint and keyset URL. It also
   shows an OAuth2 access token URL and an OAuth2 audience: fill in both.
2. Add a deployment for it, which gives the deployment ID, and a link with the
   course's address.

## Schoology

1. Add an app of the type *LTI 1.3* with the three addresses, and install it for
   the organisation. Schoology shows the client ID and deployment ID.
2. In SCORMCraft:
   - Issuer: `https://schoology.schoology.com`
   - Authentication request URL: `https://lti-service.svc.schoology.com/lti-service/authorize-redirect`
   - Public keyset URL: `https://lti-service.svc.schoology.com/lti-service/.well-known/jwks`

## Good to know

- **Progress is kept for each link.** The same course in two classes is taken
  separately in each.
- **Republishing** a course updates it for everyone at once. Stopping sharing
  closes it in the LMS too.
- **"Open the course in a new tab"** shows when a browser keeps no cookies for a
  page inside another. The learner is signed in again in the new tab.
- **Disconnecting an LMS** deletes its learners' progress from this server.
- **What is kept:** the LMS's own ID for the learner, their name if the LMS
  sends it, whether they teach the class, the class, and their place and score.
- **The signing key** is kept in the server's database. Look after its backups:
  whoever has it could send grades to your LMS as this server.
- **An LMS on a private network, or without HTTPS**, is refused unless the
  server runs with `SCORMCRAFT_LTI_PRIVATE=1`. Set it only where everyone who
  manages the organisation may also reach that network.
