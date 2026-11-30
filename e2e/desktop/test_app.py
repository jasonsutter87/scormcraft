"""End-to-end tests of the SCORMCraft Mac app: the same studio as the web
build, in its own window with the server inside it. Each test starts the
app with fresh data.

    cargo build -p scormcraft-studio --no-default-features --features desktop
    python3 e2e/desktop/test_app.py [name ...]
"""

import json
import sys
import time
import traceback
from pathlib import Path

from drive import App, Failed, ROOT

PASSPHRASE = "a long enough passphrase 42"


def sign_up(app, email="desk@example.com"):
    """The app has no sign-in: it opens straight to the course library."""
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=60, what="the course library")


def tenant(app):
    me = app.api("GET", "/api/v1/me")
    return me["data"]["tenants"][0]["id"]


def import_sample(app, name):
    course = json.loads((ROOT / f"examples/courses/{name}.json").read_text())
    # Free to move between slides, as the web tests have it.
    course["navigation"]["mode"] = "free"
    for scene in course["scenes"]:
        scene["locked"] = False
    t = tenant(app)
    r = app.api("POST", f"/api/v1/tenants/{t}/import", course)
    if r["status"] != 201:
        raise Failed(f"import {name}: {r}")
    return r["data"]["course"]["id"]


def open_course(app, title):
    app.run("location.hash = '';")
    app.click(title, role="a, button, [role=link]")
    app.wait("return !!document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage')", timeout=30, what="the editor canvas")


def wait_saved(app):
    app.text_visible("Saved", timeout=30)


# ---------------------------------------------------------------------------


def test_signed_in_after_a_restart(app):
    """The session the server hands out is kept, so a restart doesn't sign you out."""
    sign_up(app)
    data = app.data
    app.close()
    again = App(data_dir=data, out_dir=app.out)
    try:
        again.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=60, what="the library, still signed in")
        session = data / "session"
        assert session.exists() and oct(session.stat().st_mode)[-3:] == "600", "the session is kept, for the user only"
    finally:
        again.close()


def test_import_edit_and_present(app):
    """A sample course imports, opens with its pictures, takes an edit and plays."""
    sign_up(app)
    import_sample(app, "customer-service")
    app.run("scormcraft:reload")
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=30)
    open_course(app, "Customer Service Basics")
    app.shot("import-editor")
    # Pictures come from the server inside the app.
    app.wait("return [...document.querySelectorAll('.slide-thumb img, main img')].some(i => i.complete && i.naturalWidth > 0) || document.querySelectorAll('main img').length === 0", timeout=30, what="pictures to load")

    app.click("Slide 2:", role="button")
    before = app.count("main[aria-label=\"Slide canvas\"] .scormcraft-stage [data-id]")
    app.click("Add a text box")
    app.wait(f"return document.querySelectorAll('main[aria-label=\"Slide canvas\"] .scormcraft-stage [data-id]').length > {before}", what="the new text box")
    wait_saved(app)

    app.click("Present")
    app.wait("return !!document.querySelector('[role=dialog][aria-label=\"Slide show\"] .scormcraft-player')", what="the slide show")
    app.text_visible("1 / 12")
    app.click("Next")
    app.text_visible("2 / 12")
    app.shot("import-present")
    app.click("End Show")


def test_pop_out_a_pane(app):
    """Notes opens in a native window of its own and docks again when it closes."""
    sign_up(app)
    import_sample(app, "phishing-awareness")
    app.run("scormcraft:reload")
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=30)
    open_course(app, "Spotting Phishing Emails")
    app.wait("return !!document.querySelector('[aria-label=\"Slide notes\"]')", what="docked notes")
    app.click("Open Notes in a new window")
    deadline = time.time() + 20
    while time.time() < deadline and not any("Notes" in w for w in app.windows()):
        time.sleep(0.3)
    if not any("Notes" in w for w in app.windows()):
        raise Failed(f"no Notes window: {app.windows()}")
    app.wait("return !document.querySelector('[aria-label=\"Slide notes\"]')", what="the pane to leave the editor")
    app.shot("popout")


def test_export_a_package(app):
    """File > Export saves the package where the user says."""
    sign_up(app)
    import_sample(app, "customer-service")
    app.run("scormcraft:reload")
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=30)
    open_course(app, "Customer Service Basics")
    app.click("File")
    app.click("Export")
    app.wait("const l = [...document.querySelectorAll('body *')].find(e => e.childElementCount === 0 && e.offsetParent !== null && e.textContent.trim() === 'SCORM 1.2'); if (l) setTimeout(() => l.click(), 0); return !!l;", what="SCORM 1.2")
    app.click("Download package")
    deadline = time.time() + 60
    while time.time() < deadline and not list(app.saved.glob("*-scorm12.zip")):
        time.sleep(0.5)
    files = list(app.saved.glob("*-scorm12.zip"))
    if not files or files[0].stat().st_size < 10_000:
        raise Failed(f"no package saved: {list(app.saved.iterdir())}")
    app.text_visible(f"Saved {files[0].name}.")


def test_welcome_rename_and_delete(app):
    """An empty library welcomes; the example opens; a course renames and deletes."""
    sign_up(app)
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the welcome screen")
    app.shot("welcome")
    app.click("Open an example course")
    app.wait("return !!document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage')", timeout=60, what="the example in the editor")
    app.click("File")
    app.click("Close")
    app.wait("return !!document.querySelector('ul.studio-course-grid')", what="the course cards")
    app.shot("library-cards")
    app.click("Rename")
    app.fill("Course title", "Renamed example")
    app.click("Save")
    app.wait("return [...document.querySelectorAll('.studio-course strong')].some(e => e.textContent.trim() === 'Renamed example')", what="the new title")
    app.click("Delete Renamed example")
    app.wait('return document.body.textContent.includes("permanently deletes \\"Renamed example\\"")', what="the delete confirmation naming the course")
    app.click("Yes, delete")
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the welcome screen again")


TESTS = [test_welcome_rename_and_delete, test_signed_in_after_a_restart, test_import_edit_and_present, test_pop_out_a_pane, test_export_a_package]


def main(names):
    out = Path("/tmp") if False else None
    failed = 0
    for t in TESTS:
        if names and t.__name__ not in names:
            continue
        app = App(out_dir=out)
        started = time.time()
        try:
            t(app)
            bad = app.panics()
            if bad:
                raise Failed("panics:\n" + "\n".join(bad[:5]))
            print(f"  ok    {t.__name__} ({time.time() - started:.0f}s)")
            app.close()
            app.cleanup()
        except Exception as e:
            failed += 1
            try:
                app.shot(f"failed-{t.__name__}")
            except Exception:
                pass
            print(f"  FAIL  {t.__name__}: {e}")
            if not isinstance(e, Failed):
                traceback.print_exc()
            print("        log and shots in", app.tmp)
            print("\\n".join("        " + l for l in app.tail(25).splitlines()))
            app.close()
    print("failed" if failed else "passed", f"({failed} failed)")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
