#!/bin/sh
# scripts/try-linux.sh FILE.deb|FILE.AppImage (PICTURE=file.png keeps a picture): opens it in a throwaway Ubuntu or Fedora
# container, and fails if its window stays blank (#384). An AppImage gets what every desktop has and
# no WebKit; a .deb gets only what it asks for itself.
set -e
FILE=$1
export DEBIAN_FRONTEND=noninteractive DISPLAY=:9 HOME=/tmp/home XDG_DATA_HOME=/tmp/home/data WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
install() {
  if command -v apt-get >/dev/null; then
    apt-get update -qq >/dev/null && apt-get install -y -qq --no-install-recommends xvfb imagemagick procps dbus-daemon fonts-dejavu-core "$@" >/tmp/install 2>&1
  else
    dnf install -y -q xorg-x11-server-Xvfb ImageMagick procps-ng dbus-daemon dejavu-sans-fonts "$@" >/tmp/install 2>&1
  fi
}
case $FILE in
  *.deb) cp "$FILE" /tmp/app.deb; set -- /tmp/app.deb ;;
  *) if command -v apt-get >/dev/null
     then set -- libegl1 libgl1 libgles2 libgbm1 libgl1-mesa-dri libfontconfig1 libfreetype6 libharfbuzz0b libfribidi0 libgpg-error0 libgmp10 libp11-kit0 libcom-err2 libexpat1 libuuid1 libasound2t64 libx11-xcb1 libwayland-client0 libwayland-cursor0 libwayland-egl1 libwayland-server0
     else set -- libglvnd-gles mesa-libEGL mesa-libGL mesa-libgbm mesa-dri-drivers fontconfig freetype harfbuzz fribidi libgpg-error gmp p11-kit libcom_err expat libuuid alsa-lib libX11-xcb libwayland-client libwayland-cursor libwayland-egl libwayland-server; fi ;;
esac
PICTURE=${PICTURE:-/tmp/window.png}
# Again after a minute, up to five times: the systems' own download servers are sometimes away.
tries=1
until install "$@"; do
  [ $tries -lt 5 ] || { echo "FAILED: it can't be installed"; tail -20 /tmp/install; exit 1; }
  tries=$((tries + 1)); sleep 60
done
mkdir -p "$XDG_DATA_HOME" /tmp/try && cd /tmp/try
case $FILE in
  *.deb) PROGRAM=$(dpkg -L scormcraft-studio | grep '^/usr/bin/' | head -1) ;;
  *) # A container has no FUSE, so it is unpacked first; the same AppRun starts it.
     cp "$FILE" app; chmod +x app; ./app --appimage-extract >/dev/null; PROGRAM=/tmp/try/squashfs-root/AppRun ;;
esac
if ldd "$(readlink -f "$(find "$(dirname "$PROGRAM")" -maxdepth 3 -name scormcraft-studio -type f | head -1)")" | grep 'not found'; then echo "FAILED: libraries are missing"; exit 1; fi
Xvfb :9 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
dbus-run-session "$PROGRAM" >/tmp/log 2>&1 &
app=$!
# A blank window is one color below its menu bar; the studio has a lot more.
colors=0; seconds=0
while [ "$colors" -lt 50 ] && [ $seconds -lt 60 ]; do
  sleep 3; seconds=$((seconds + 3))
  kill -0 $app 2>/dev/null || { echo "FAILED: it closed by itself"; cat /tmp/log; exit 1; }
  import -window root "$PICTURE"
  colors=$($(command -v magick || command -v convert) "$PICTURE" -gravity center -crop 60%x60%+0+0 +repage -format %k info:)
done
[ "$colors" -ge 50 ] || { echo "FAILED: its window is blank ($colors colors)"; ps ax -o args | grep WebKit; cat /tmp/log; exit 1; }
kill $app
echo "ok: $(. /etc/os-release; echo "$PRETTY_NAME"): $(basename "$FILE") opens and draws the studio ($colors colors after $seconds s)"
