"""The Mac app opens, signs up, makes a course, edits it and presents it.

Run after `cargo build -p scormcraft-studio --no-default-features --features desktop`:
    python3 e2e/desktop/smoke.py [screenshot dir]
"""

import sys

from drive import App, Failed


def main(out=None):
    app = App(out_dir=out)
    try:
        app.text_visible("Sign in to continue", timeout=60)
        app.shot("01-sign-in")
        app.click("Create an account")
        app.fill("Your name", "Desk Top")
        app.fill("Organisation", "Mac Co")
        app.fill("Email", "desk@example.com")
        app.fill("Password", "a long enough passphrase 42")
        app.click("Create account")
        app.wait("return !!document.querySelector('[aria-label=\"New course title\"]')", what="the course library")
        app.shot("02-library")

        app.fill("New course title", "Desktop course")
        app.click("New course")
        app.wait("return !!document.querySelector('main[aria-label=\"Slide canvas\"] .scormcraft-stage')", timeout=30, what="the editor canvas")
        app.shot("03-editor")

        app.click("Present")
        app.wait("return !!document.querySelector('[role=dialog][aria-label=\"Slide show\"] .scormcraft-player')", what="the slide show")
        app.shot("04-present")
        app.click("End Show")

        bad = app.panics()
        if bad:
            raise Failed("panics:\n" + "\n".join(bad))
        print("ok: signed up, made a course, opened the editor, presented")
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
