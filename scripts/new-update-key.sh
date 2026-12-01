#!/bin/sh
# Make SCORMCraft's update-signing key. RUN THIS YOURSELF, in your own Terminal:
#
#   scripts/new-update-key.sh          # the first key, id "v1"
#   scripts/new-update-key.sh v2       # a later key, for a rotation (see CONTRIBUTING.md)
#
# It makes an Ed25519 key, encrypted with a passphrase that openssl asks you for
# (typed, not shown), in ~/.scormcraft-keys/ (never overwritten). It then writes the
# PUBLIC half into crates/updater/update-keys.txt, which you commit, and prints the
# two commands that put the private key and passphrase in GitHub's secrets for you to run.
# The private key and the passphrase are never printed, stored by this script, or sent anywhere.
set -eu

ID=${1:-v1}
case "$ID" in
  *[!A-Za-z0-9._-]* | "") echo "key id: letters, digits, . _ - only" >&2; exit 2 ;;
esac
[ "${#ID}" -le 32 ] || { echo "key id: 32 characters at most" >&2; exit 2; }

REPO=jasonsutter87/scormcraft
HERE=$(cd "$(dirname "$0")" && pwd)
KEYS_FILE="$HERE/../crates/updater/update-keys.txt"
DIR="$HOME/.scormcraft-keys"
if [ "$ID" = v1 ]; then NAME=update-signing-key; else NAME="update-signing-key-$ID"; fi
KEY="$DIR/$NAME.pem"
PUB="$DIR/$NAME.pub.pem"

command -v openssl >/dev/null || { echo "openssl isn't installed" >&2; exit 1; }
# macOS's own openssl (LibreSSL) can't sign Ed25519 files the way the release does; Homebrew's can.
if ! openssl pkeyutl -help 2>&1 | grep -q rawin; then
  echo "This openssl can't sign Ed25519 files (no -rawin). On a Mac: brew install openssl, then run this again with it first in your PATH:" >&2
  echo "  PATH=\"\$(brew --prefix openssl)/bin:\$PATH\" $0 $ID" >&2
  exit 1
fi

umask 077
mkdir -p "$DIR"
chmod 700 "$DIR"
if [ -e "$KEY" ] || [ -e "$PUB" ]; then
  echo "$KEY already exists. I won't overwrite a signing key." >&2
  echo "If you really mean to start over, move it somewhere safe yourself first (losing it means every installed app must be reinstalled by hand)." >&2
  exit 1
fi

echo "Making the key. openssl will ask you to choose a passphrase (twice). Nothing is shown as you type."
echo "Use a long one and put it in your password manager now."
openssl genpkey -algorithm ed25519 -aes-256-cbc -out "$KEY"
chmod 600 "$KEY"

echo
echo "Now openssl needs the passphrase once more, to read out the PUBLIC key."
openssl pkey -in "$KEY" -pubout -out "$PUB"
chmod 644 "$PUB"
# The raw 32-byte public key is the last 32 bytes of its DER form.
B64=$(openssl pkey -pubin -in "$PUB" -outform DER | tail -c 32 | openssl base64 -A)
[ "${#B64}" -eq 44 ] || { echo "couldn't read the public key" >&2; exit 1; }
FINGERPRINT=$(openssl pkey -pubin -in "$PUB" -outform DER | tail -c 32 | openssl dgst -sha256 | sed 's/^.*= //' | cut -c1-16)

echo
echo "Public key $ID ($FINGERPRINT):"
echo "  key $ID $B64"

if [ -f "$KEYS_FILE" ]; then
  if grep -q '^key placeholder ' "$KEYS_FILE"; then
    # The first real key replaces the placeholder and becomes the signing key.
    sed -e '/^signing placeholder$/d' -e '/^key placeholder /d' "$KEYS_FILE" > "$KEYS_FILE.new"
    printf 'signing %s\nkey %s %s\n' "$ID" "$ID" "$B64" >> "$KEYS_FILE.new"
    mv "$KEYS_FILE.new" "$KEYS_FILE"
    echo "Wrote it to crates/updater/update-keys.txt (replacing the placeholder; $ID is now the signing key)."
  elif grep -q "^key $ID " "$KEYS_FILE"; then
    echo "crates/updater/update-keys.txt already lists a key $ID; left it alone."
  else
    printf 'key %s %s\n' "$ID" "$B64" >> "$KEYS_FILE"
    echo "Added it to crates/updater/update-keys.txt. The 'signing' line is unchanged: CI keeps signing with the old key"
    echo "until you ship a release that carries this one and then change that line (CONTRIBUTING.md, 'Signing updates')."
  fi
  echo
  echo "1. Commit that change (it holds only the public key):"
  echo "     git add crates/updater/update-keys.txt && git commit -m 'Add update signing key $ID' && git push"
else
  echo "(Run from a SCORMCraft checkout to have it written to crates/updater/update-keys.txt; otherwise add the line above to that file yourself.)"
fi

echo
echo "2. Put the private key and its passphrase in GitHub's secrets. Run these yourself:"
echo "     gh secret set UPDATE_SIGNING_KEY --env release -R $REPO < $KEY"
echo "     gh secret set UPDATE_SIGNING_KEY_PASSPHRASE --env release -R $REPO      (it asks you to type the passphrase)"
if [ "$ID" != v1 ]; then
  echo "   (Only when you switch signing to $ID; until then the secrets hold the old key.)"
fi
echo
echo "3. Back it up NOW. Store $KEY and its passphrase in your password manager."
echo "   If the key or the passphrase is lost, no update can be signed again and every installed"
echo "   SCORMCraft has to be reinstalled by hand. If it leaks, anyone can ship code to every install."
echo "   The Mac script (scripts/release-mac.sh) signs with $KEY and asks for the passphrase."
