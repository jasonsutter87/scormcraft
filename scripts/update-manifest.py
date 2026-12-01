#!/usr/bin/env python3
"""Sign update files and build latest.json (the file the app's updater reads).

  update-manifest.py sign FILE...
      Writes FILE.sig (base64 Ed25519 signature, made by `openssl pkeyutl -sign -rawin`).
  update-manifest.py fragment --platform KEY --url URL FILE
      Writes platform-KEY.json: {url, signature, size, sha256} for FILE (FILE.sig must exist).
  update-manifest.py manifest --tag vX.Y.Z --key-id ID --out latest.json FRAGMENT...
      Joins the fragments into latest.json, with the CHANGELOG notes, and signs it (latest.json.sig).

The key: the file UPDATE_SIGNING_KEY_FILE (an encrypted PEM). Its passphrase is read from the
environment variable UPDATE_SIGNING_KEY_PASSPHRASE (CI); if that isn't set openssl asks on the terminal.
Standard library only; the key and passphrase are never printed.
"""
import argparse
import base64
import datetime
import hashlib
import json
import os
import re
import subprocess
import sys


def sign(path):
    key = os.environ.get("UPDATE_SIGNING_KEY_FILE")
    if not key or not os.path.isfile(key):
        sys.exit("UPDATE_SIGNING_KEY_FILE must name the signing key file")
    cmd = ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", path, "-out", path + ".sigbin"]
    if "UPDATE_SIGNING_KEY_PASSPHRASE" in os.environ:
        cmd[2:2] = ["-passin", "env:UPDATE_SIGNING_KEY_PASSPHRASE"]
    subprocess.run(cmd, check=True)
    with open(path + ".sigbin", "rb") as f:
        raw = f.read()
    os.remove(path + ".sigbin")
    if len(raw) != 64:
        sys.exit(f"{path}: openssl didn't make a 64-byte Ed25519 signature")
    with open(path + ".sig", "w") as f:
        f.write(base64.b64encode(raw).decode() + "\n")


def fragment(platform, url, path):
    data = open(path, "rb").read()
    sig = open(path + ".sig").read().strip()
    out = {"platform": platform, "url": url, "signature": sig, "size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    with open(f"platform-{platform}.json", "w") as f:
        json.dump(out, f, indent=2)


def notes_for(version):
    text = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "CHANGELOG.md")).read()
    m = re.search(r"^## \[" + re.escape(version) + r"\][^\n]*\n(.*?)(?=^## \[|\Z)", text, re.S | re.M)
    return m.group(1).strip() if m else ""


def manifest(tag, key_id, out, fragments):
    version = tag.lstrip("v")
    platforms = {}
    for p in fragments:
        d = json.load(open(p))
        platforms[d.pop("platform")] = d
    if not platforms:
        sys.exit("no platform files to put in the manifest")
    doc = {
        "version": version,
        "notes": notes_for(version),
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "key_id": key_id,
        "platforms": dict(sorted(platforms.items())),
    }
    with open(out, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    sign(out)


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sign")
    s.add_argument("files", nargs="+")
    f = sub.add_parser("fragment")
    f.add_argument("--platform", required=True)
    f.add_argument("--url", required=True)
    f.add_argument("file")
    m = sub.add_parser("manifest")
    m.add_argument("--tag", required=True)
    m.add_argument("--key-id", required=True)
    m.add_argument("--out", default="latest.json")
    m.add_argument("fragments", nargs="+")
    a = ap.parse_args()
    if a.cmd == "sign":
        for p in a.files:
            sign(p)
    elif a.cmd == "fragment":
        fragment(a.platform, a.url, a.file)
    else:
        manifest(a.tag, a.key_id, a.out, a.fragments)


main()
