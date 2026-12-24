# Connect an LMS with LTI 1.3

Learners open your published courses from a link in their LMS. The LMS signs
them in, so they need no SCORMCraft account, and this server keeps their place
for the next visit.

It needs a SCORMCraft server that learners can reach over HTTPS, with
`SCORMCRAFT_PUBLIC_URL` set to its address. The desktop app can't do it.

What it doesn't do yet: send grades back (#101), or let a teacher pick a course
from inside the LMS (#102).

> SCORMCraft has been tested with a stand-in LMS, **not yet with any of these**.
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

   The keyset is empty for now: SCORMCraft sends nothing to the LMS that would
   need a key.
3. Copy back what the LMS gives you: its issuer, a client ID, its
   authentication request URL, its public keyset URL and a deployment ID.
   Save, and the connection says **Ready**.
4. Publish a course under **File › Export › Share by link**, and copy its
   **Link for your LMS**. That is the address (target link URI, tool URL) of the
   link you make in the LMS, one for each course.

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

Canvas's beta and test sites use `sso.beta.` and `sso.test.` addresses.

## Moodle

1. As an administrator, go to **Site administration › Plugins › Activity
   modules › External tool › Manage tools** and choose **configure a tool
   manually**. Pick *LTI 1.3*, and *Keyset URL* as the public key type. Enter
   the three addresses, and a course link as the tool URL.
2. Save, then open **View configuration details** on the tool. It lists the
   platform ID (the issuer), client ID, deployment ID, public keyset URL and
   authentication request URL.

## Blackboard

1. Register an application in the developer portal with the three addresses.
   Its application ID is the **client ID**, and the portal shows the issuer,
   the authentication request URL and the public keyset URL.
2. In Learn, an administrator registers that client ID under **LTI Tool
   Providers › Register LTI 1.3/Advantage Tool**, which shows the deployment ID.

## Brightspace

1. In **Manage Extensibility › LTI Advantage**, register a tool (*Standard*)
   with the three addresses. Brightspace shows the client ID, issuer (your
   site's address), OpenID Connect authentication endpoint and keyset URL.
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
- **An LMS on a private network, or without HTTPS**, is refused unless the
  server runs with `SCORMCRAFT_LTI_PRIVATE=1`. Set it only where everyone who
  manages the organisation may also reach that network.
