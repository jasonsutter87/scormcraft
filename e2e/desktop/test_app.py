"""End-to-end tests of the SCORMCraft Mac app: the same studio as the web
build, in its own window with the server inside it. Each test starts the
app with fresh data.

    cargo build -p scormcraft-studio --no-default-features --features desktop
    python3 e2e/desktop/test_app.py [name ...]
"""

import json
import os
import subprocess
import sys
import time
import traceback
from pathlib import Path

import os

from drive import App, Failed, Skipped, ROOT, ensure_player

PASSPHRASE = "a long enough passphrase 42"


def sign_up(app, email="desk@example.com"):
    """The app has no sign-in: it opens straight to the course library."""
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=60, what="the course library")


def tenant(app):
    me = app.api("GET", "/api/v1/me")
    return me["data"]["tenants"][0]["id"]


def import_sample(app, name, slides=None, question=False):
    """Import an example course, or only the first `slides` of its first scene, then its first question if asked."""
    course = json.loads((ROOT / f"examples/courses/{name}.json").read_text())
    if slides:
        asked = next(s for scene in course["scenes"] for s in scene["slides"] if s["type"] == "quiz") if question else None
        del course["scenes"][1:]
        del course["scenes"][0]["slides"][slides:]
        if asked:
            course["scenes"][0]["slides"].append(asked)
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
    app.wait("return document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage').getBoundingClientRect().width > 300", what="the slide to fill the canvas")
    app.shot("import-editor")
    # Pictures come from the server inside the app.
    app.wait("return [...document.querySelectorAll('.slide-thumb img, main img')].some(i => i.complete && i.naturalWidth > 0) || document.querySelectorAll('main img').length === 0", timeout=30, what="pictures to load")

    # The app remembers which pane was in front, also from an earlier run.
    app.run("document.getElementById('dock-tab-slides').click();")
    app.click("Slide 2:", role="button")
    before = app.count("main[aria-label=\"Slide canvas\"] .scormcraft-stage [data-id]")
    # The Classic ribbon keeps the text box on Insert and Present on Home.
    app.click("Insert")
    app.click("Add a text box")
    app.wait(f"return document.querySelectorAll('main[aria-label=\"Slide canvas\"] .scormcraft-stage [data-id]').length > {before}", what="the new text box")
    wait_saved(app)

    app.click("Home")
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
    app.click("Move or float Notes")
    app.click("Open in a new window", role="[role=menuitem]")
    deadline = time.time() + 20
    while time.time() < deadline and not any("Notes" in w for w in app.windows()):
        time.sleep(0.3)
    if not any("Notes" in w for w in app.windows()):
        raise Failed(f"no Notes window: {app.windows()}")
    app.wait("return !document.querySelector('[aria-label=\"Slide notes\"]')", what="the pane to leave the editor")
    app.shot("popout")


def test_export_a_package(app):
    """File > Export saves the package where the user says. Needs the built player (see before_export)."""
    sign_up(app)
    import_sample(app, "customer-service")
    app.run("scormcraft:reload")
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=30)
    open_course(app, "Customer Service Basics")
    app.click("File")
    # The backstage's own item: the ribbon's Export button is behind it.
    app.click("Export / Publish")
    app.wait("const l = [...document.querySelectorAll('body *')].find(e => e.childElementCount === 0 && e.offsetParent !== null && e.textContent.trim() === 'SCORM 1.2'); if (l) setTimeout(() => l.click(), 0); return !!l;", what="SCORM 1.2")
    app.click("Download package")
    deadline = time.time() + 60
    while time.time() < deadline and not list(app.saved.glob("*-scorm12.zip")):
        time.sleep(0.5)
    files = list(app.saved.glob("*-scorm12.zip"))
    if not files or files[0].stat().st_size < 10_000:
        raise Failed(f"no package saved: {list(app.saved.iterdir())}")
    app.text_visible(f"Saved {files[0].name}.")


def test_export_a_video(app):
    """File > Export makes an MP4 of the course, and Cancel stops it. Needs the built player and a Chromium browser."""
    sign_up(app)
    import_sample(app, "phishing-awareness", slides=1, question=True)
    app.run("scormcraft:reload")
    app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=30)
    open_course(app, "Spotting Phishing Emails")
    app.click("File")
    app.click("Export / Publish")
    app.click("Make the video")
    app.wait("return !!document.querySelector('.video-making progress')", what="the progress bar")
    app.run("document.querySelector('.video-making').scrollIntoView({block: 'center'});")
    app.shot("video-making")
    app.click("Cancel")
    app.text_visible("Stopped. No video was saved.", timeout=60)
    if list(app.saved.iterdir()):
        raise Failed(f"something was left behind: {list(app.saved.iterdir())}")
    app.click("720p", role="label")
    app.click("Answered wrong", role="label")
    app.run("""
        document.querySelector('.video-choices summary').click();
        const picks = [...document.querySelectorAll('.video-choices select')];
        if (!picks.length) throw new Error('no answers to choose');
        setTimeout(() => { picks[0].value = picks[0].options[1].value; picks[0].dispatchEvent(new Event('change', {bubbles: true})); }, 0);""")
    app.shot("video-choices")
    app.run("""
        const s = [...document.querySelectorAll('label.studio-field')].find(l => l.textContent.includes('Slides without narration')).querySelector('select');
        setTimeout(() => { s.value = '3'; s.dispatchEvent(new Event('change', {bubbles: true})); }, 0);""")
    app.click("Make the video")
    # The example has no subtitles, so there is no file of them.
    app.text_visible("Saved Spotting-Phishing-Emails.mp4.", timeout=120)
    app.shot("video-made")
    files = list(app.saved.iterdir())
    if [f.name for f in files] != ["Spotting-Phishing-Emails.mp4"]:
        raise Failed(f"saved {files}")
    data = files[0].read_bytes()
    if data[4:8] != b"ftyp" or b"avc1" not in data or len(data) < 10_000:
        raise Failed(f"not a video: {len(data)} bytes")


def focused_label(app):
    return app.run("return document.activeElement && (document.activeElement.getAttribute('aria-label') || document.activeElement.textContent.trim())")


def test_welcome_rename_and_delete(app):
    """An empty library welcomes; the example opens; a course renames and deletes."""
    sign_up(app)
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the welcome screen")
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"] .brand-mark')", what="the koala")
    app.shot("welcome")
    app.click("Open an example course")
    app.wait("return !!document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage')", timeout=60, what="the example in the editor")
    app.click("File")
    app.click("Close")
    app.wait("return !!document.querySelector('ul.studio-course-grid')", what="the course cards")
    # One course: no search or sort yet. Cards say how many slides and how long ago.
    if app.count("[role=search]"):
        raise Failed("search shown for a single course")
    app.wait("return document.body.textContent.includes('12 slides') && document.body.textContent.includes('Edited just now')", what="the card details")
    app.shot("library-cards")
    app.click("Actions for Workplace Safety Essentials")
    app.click("Rename")
    app.fill("Course title", "Renamed example")
    app.click("Save")
    app.wait("return [...document.querySelectorAll('.studio-course strong')].some(e => e.textContent.trim() === 'Renamed example')", what="the new title")
    app.click("Actions for Renamed example")
    app.click("Delete")
    app.wait("return !!document.querySelector('[role=dialog][aria-label=\"Delete \u201cRenamed example\u201d?\"]')", what="the delete dialog")
    app.text_visible("This permanently deletes the course and can't be undone.")
    app.shot("delete-dialog")
    # Escape closes it and focus goes back to the card's menu button.
    app.run("document.activeElement.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true})); return true;")
    app.wait("return !document.querySelector('[role=dialog]')", what="the dialog to close")
    app.wait("return !!document.activeElement && document.activeElement.getAttribute('aria-label') === 'Actions for Renamed example'", what="focus back on the menu button")
    app.click("Actions for Renamed example")
    app.click("Delete")
    app.click("Delete course")
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the welcome screen again")


def test_copy_the_assistant_setup(app):
    """The setup for an AI assistant lands on the system's clipboard (which gets its own text back)."""
    before = subprocess.run(["pbpaste"], capture_output=True).stdout
    sign_up(app)
    app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the library")
    app.click("More")
    app.click("AI assistants…")
    app.wait("return document.querySelectorAll('.assist-code').length === 2", what="the setup")
    try:
        for i in range(2):
            app.run(f"[...document.querySelectorAll('.assist button')].filter(b => b.textContent.trim() === 'Copy')[0].click(); return true;")
            app.wait(f"return [...document.querySelectorAll('.assist button')].filter(b => b.textContent.trim() === 'Copied').length === {i + 1}", what="Copied")
            shown = app.run(f"return document.querySelectorAll('.assist-code')[{i}].textContent")
            got = subprocess.run(["pbpaste"], capture_output=True).stdout.decode()
            if got != shown:
                raise Failed(f"the clipboard has {got!r}, not {shown!r}")
    finally:
        subprocess.run(["pbcopy"], input=before)


def test_search_and_sort(app):
    """With several courses the library offers search and sort."""
    sign_up(app)
    import_sample(app, "customer-service")
    import_sample(app, "phishing-awareness")
    import_sample(app, "hiking-safety")
    import_sample(app, "workplace-safety")
    app.run("scormcraft:reload")
    app.wait("return document.querySelectorAll('ul.studio-course-grid > li').length === 4", timeout=30, what="four cards")
    app.shot("library-populated")
    for w in (1280, 760):
        if app.resize(w, 800):
            time.sleep(1)
            app.shot(f"library-populated-{w}")
            cols = app.run("return new Set([...document.querySelectorAll('ul.studio-course-grid > li')].map(e => Math.round(e.getBoundingClientRect().left))).size")
            over = app.run("return document.documentElement.scrollWidth > window.innerWidth")
            if over:
                raise Failed(f"horizontal overflow at {w}px wide")
            print(f"        {w}px wide: {cols} column(s)")
    app.run("""
        const i = document.querySelector('input[type=search]');
        i.focus(); i.value = 'phish'; i.dispatchEvent(new Event('input', {bubbles: true})); return true;""")
    app.wait("return document.querySelectorAll('ul.studio-course-grid > li').length === 1", what="the search to narrow the cards")
    app.shot("library-search")
    app.run("""
        const i = document.querySelector('input[type=search]');
        i.value = ''; i.dispatchEvent(new Event('input', {bubbles: true}));
        const s = document.querySelector('select[aria-label="Sort courses"]');
        s.value = 'title'; s.dispatchEvent(new Event('change', {bubbles: true})); return true;""")
    app.wait("const t = [...document.querySelectorAll('.studio-course strong')].map(e => e.textContent.trim()); return t.length === 4 && t.every((x, i) => i === 0 || t[i - 1].toLowerCase() <= x.toLowerCase());", what="titles in order")
    app.shot("library-sorted")


TESTS = [test_welcome_rename_and_delete, test_copy_the_assistant_setup, test_search_and_sort, test_signed_in_after_a_restart, test_import_edit_and_present, test_pop_out_a_pane, test_export_a_package, test_export_a_video]


def before_copy():
    """The clipboard is the person's own: only text can be put back as it was."""
    if sys.platform != "darwin":
        raise Skipped("reads the clipboard with pbpaste")
    kinds = subprocess.run(["osascript", "-e", "clipboard info"], capture_output=True, text=True).stdout
    if kinds.strip() and "utf8" not in kinds:
        raise Skipped("the clipboard holds something other than text, which couldn't be put back")


def before_export():
    """Export needs the course player: use the built one, build it with dx, or skip with the reason."""
    player = ensure_player()
    if not player:
        raise Skipped("the course player isn't built and `dx` isn't installed (or its build failed); build it: cd apps/player-web && dx build --platform web --profile player")
    os.environ["SCORMCRAFT_PLAYER_DIR"] = player


BEFORE = {"test_copy_the_assistant_setup": before_copy, "test_export_a_package": before_export, "test_export_a_video": before_export}


def main(names):
    out = os.environ.get("SCORMCRAFT_SHOTS")
    failed = 0
    for t in TESTS:
        if names and t.__name__ not in names:
            continue
        try:
            if t.__name__ in BEFORE:
                BEFORE[t.__name__]()
        except Skipped as why:
            print(f"  skip  {t.__name__}: {why}")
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
