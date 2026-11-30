"""The Mac app opens (no sign-in), makes a course, edits it and presents it.

Run after `cargo build -p scormcraft-studio --no-default-features --features desktop`:
    python3 e2e/desktop/smoke.py [screenshot dir]
"""

import sys

from drive import App, Failed


def main(out=None):
    app = App(out_dir=out)
    try:
        # No sign-in: the app opens straight to the library.
        app.wait("return !!document.querySelector('main[aria-label=\"Course library\"]')", timeout=60, what="the course library")
        # No courses yet: the welcome screen offers three ways to start.
        app.wait("return !!document.querySelector('section[aria-label=\"Welcome\"]')", what="the welcome screen")
        app.shot("02-welcome")

        app.click("Start a blank course")
        app.wait("return !!document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage')", timeout=30, what="the editor canvas")
        app.shot("03-editor")

        app.click("Present")
        app.wait("return !!document.querySelector('[role=dialog][aria-label=\"Slide show\"] .scormcraft-player')", what="the slide show")
        app.shot("04-present")
        app.click("End Show")

        bad = app.panics()
        if bad:
            raise Failed("panics:\n" + "\n".join(bad))
        print("ok: opened, made a course, opened the editor, presented")
    except Failed as e:
        app.shot("failed")
        print("FAILED:", e)
        print("--- log ---\n" + app.tail(60))
        sys.exit(1)
    finally:
        app.close()
        print("shots and log in", app.tmp)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else None)
