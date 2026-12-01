"""Drive the SCORMCraft Mac app the way Playwright drives the browser.

The app (a development build, `--features desktop`) runs each script written
to its SCORMCRAFT_DRIVE_DIR as the body of an async function in its window and
writes what it returns beside it (see `apps/studio/src/desktop`). This module
launches the app with fresh data, sends scripts, waits for conditions and
screenshots the app's own window (never the screen).
"""

import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APP = Path(os.environ.get("SCORMCRAFT_APP") or ROOT / "target/debug/scormcraft-studio")
HERE = Path(__file__).resolve().parent


class Failed(AssertionError):
    pass


class Skipped(Exception):
    """A test that can't run here, with the reason."""


def find_player():
    """The built web player (what exports ship), or None."""
    dirs = [os.environ.get("SCORMCRAFT_PLAYER_DIR")]
    for target in (os.environ.get("CARGO_TARGET_DIR"), str(ROOT / "target")):
        if target:
            dirs.append(str(Path(target) / "dx/scormcraft-player-web/release/web/public"))
    for d in dirs:
        if d and (Path(d) / "index.html").is_file():
            return d
    return None


def ensure_player():
    """The player's folder, building it with `dx` if need be; None if it can't be had."""
    found = find_player()
    if found:
        return found
    if not shutil.which("dx"):
        return None
    r = subprocess.run(["dx", "build", "--platform", "web", "--profile", "player"], cwd=ROOT / "apps/player-web")
    return find_player() if r.returncode == 0 else None


class App:
    def __init__(self, data_dir=None, out_dir=None):
        self.tmp = Path(tempfile.mkdtemp(prefix="scormcraft-desktop-"))
        self.data = Path(data_dir) if data_dir else self.tmp / "data"
        self.drive = self.tmp / "drive"
        self.saved = self.tmp / "saved"
        self.saved.mkdir(parents=True, exist_ok=True)
        self.out = Path(out_dir) if out_dir else self.tmp / "shots"
        self.out.mkdir(parents=True, exist_ok=True)
        self.log_path = self.tmp / "app.log"
        self.n = 0
        env = dict(os.environ, SCORMCRAFT_DATA_DIR=str(self.data), SCORMCRAFT_DRIVE_DIR=str(self.drive), SCORMCRAFT_SAVE_DIR=str(self.saved), RUST_BACKTRACE="1", RUST_LOG="warn")
        self.log = open(self.log_path, "w")
        self.proc = subprocess.Popen([str(APP)], cwd=ROOT, env=env, stdout=self.log, stderr=subprocess.STDOUT)
        self.wait("return document.readyState === 'complete' && !!document.querySelector('body *')", timeout=60)

    # -- scripts ---------------------------------------------------------

    def run(self, script, timeout=30, retry=True):
        """Run `script` (an async function body) in the window; its result."""
        self.n += 1
        name = f"{self.n:05d}"
        self.drive.mkdir(parents=True, exist_ok=True)
        tmp = self.drive / f"{name}.tmpjs"
        tmp.write_text(script)
        tmp.rename(self.drive / f"{name}.js")
        out = self.drive / f"{name}.out"
        end = time.time() + timeout
        while time.time() < end:
            if self.proc.poll() is not None:
                raise Failed(f"the app quit:\n{self.tail()}")
            if out.exists():
                res = json.loads(out.read_text())
                out.unlink()
                if "error" in res and "eval has already ran" in res["error"] and retry:
                    # The window's eval channel sometimes answers twice; run it again.
                    return self.run(script, timeout=timeout, retry=False)
                if "error" in res:
                    raise Failed(f"script failed: {res['error']}\n{script}")
                return res["ok"]
            time.sleep(0.05)
        raise Failed(f"no answer in {timeout}s:\n{script}\n{self.tail()}")

    def wait(self, condition, timeout=20, what=None):
        """Wait until `condition` (a script returning true) holds."""
        end = time.time() + timeout
        last = None
        while time.time() < end:
            try:
                if self.run(condition, timeout=max(1, end - time.time())):
                    return
            except Failed as e:
                last = e
                if self.proc.poll() is not None:
                    raise
            time.sleep(0.15)
        raise Failed(f"timed out waiting for {what or condition}\n{last or ''}\n{self.tail()}")

    # -- the page, as a user sees it -------------------------------------

    def text_visible(self, text, timeout=20):
        js = f"return [...document.querySelectorAll('body *')].some(e => e.childElementCount === 0 && e.offsetParent !== null && e.textContent.trim() === {json.dumps(text)})"
        self.wait(js, timeout, what=f"text {text!r}")

    def click(self, name, role="button", timeout=20):
        """Click the visible button (or link) whose accessible text or label is `name`."""
        js = f"""
            const want = {json.dumps(name)};
            const els = [...document.querySelectorAll({json.dumps('button, [role=button], a' if role == 'button' else role)})];
            const label = e => (e.getAttribute('aria-label') || e.textContent || '').trim();
            const el = els.find(e => e.offsetParent !== null && !e.disabled && label(e) === want)
                || els.find(e => e.offsetParent !== null && !e.disabled && label(e).startsWith(want));
            if (!el) return false;
            el.scrollIntoView({{block: 'nearest'}});
            // After this script answers: what the click re-renders would
            // otherwise end it before its answer is read.
            setTimeout(() => el.click(), 0);
            return true;"""
        self.wait(js, timeout, what=f"{role} {name!r}")

    def fill(self, label, value, timeout=20):
        """Type `value` into the field labelled `label`."""
        js = f"""
            const want = {json.dumps(label)};
            let input = null;
            for (const l of document.querySelectorAll('label')) {{
                if (l.textContent.trim().startsWith(want)) {{
                    input = l.control || l.querySelector('input, textarea, select');
                    if (input) break;
                }}
            }}
            input = input || document.querySelector(`[aria-label="${{want}}"]`);
            if (!input) return false;
            const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            setTimeout(() => {{
                Object.getOwnPropertyDescriptor(proto, 'value').set.call(input, {json.dumps(value)});
                input.dispatchEvent(new Event('input', {{bubbles: true}}));
                input.dispatchEvent(new Event('change', {{bubbles: true}}));
            }}, 0);
            return true;"""
        self.wait(js, timeout, what=f"field {label!r}")

    def api(self, method, path, body=None):
        """Call the app's own server from its window, as the signed-in author."""
        js = f"""
            const r = await fetch({json.dumps(path)}, {{ method: {json.dumps(method)}, headers: {{ 'x-scormcraft-csrf': '1', 'content-type': 'application/json' }}, body: {json.dumps(json.dumps(body)) if body is not None else 'undefined'} }});
            const text = await r.text();
            let data = null; try {{ data = JSON.parse(text); }} catch (_) {{}}
            return {{ status: r.status, data }};"""
        # A repeated POST would import or create a second time.
        return self.run(js, timeout=60, retry=method == "GET")

    def count(self, selector):
        return self.run(f"return document.querySelectorAll({json.dumps(selector)}).length;")

    # -- evidence --------------------------------------------------------

    def windows(self):
        """The app's windows, by title."""
        self.window_id()
        tool = self.tmp / "winid"
        lines = subprocess.run([str(tool), "scormcraft-studio"], capture_output=True, text=True).stdout.splitlines()
        return [" ".join(l.split()[1:-2]) for l in lines if len(l.split()) > 3 and int(float(l.split()[-1])) > 100]

    def window_id(self):
        tool = self.tmp / "winid"
        if not tool.exists():
            subprocess.run(["swiftc", "-O", "-o", str(tool), str(HERE / "winid.swift")], check=True, capture_output=True)
        lines = subprocess.run([str(tool), "scormcraft-studio"], capture_output=True, text=True).stdout.splitlines()
        main = [l for l in lines if "SCORMCraft Studio" in l] or lines
        return main[-1].split()[0] if main else None

    def resize(self, width, height):
        """Resize the app window (points) with System Events; False when macOS won't allow it."""
        script = f'tell application "System Events" to tell (first process whose unix id is {self.proc.pid}) to set size of window 1 to {{{width}, {height}}}'
        return subprocess.run(["osascript", "-e", script], capture_output=True).returncode == 0

    def shot(self, name):
        """Screenshot the app's main window (only it) to `<out>/<name>.png`."""
        wid = self.window_id()
        path = self.out / f"{name}.png"
        if wid:
            subprocess.run(["screencapture", "-x", "-o", "-l", wid, str(path)], check=False)
        return path

    def tail(self, n=40):
        try:
            return "\n".join(self.log_path.read_text(errors="replace").splitlines()[-n:])
        except OSError:
            return ""

    def panics(self):
        text = self.log_path.read_text(errors="replace")
        return [l for l in text.splitlines() if "panicked" in l or "cannot call wasm-bindgen" in l]

    def close(self):
        self.proc.terminate()
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.log.close()

    def cleanup(self):
        shutil.rmtree(self.tmp, ignore_errors=True)
