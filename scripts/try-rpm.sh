#!/bin/sh
# scripts/try-rpm.sh dnf|zypper FILE.rpm: installs it in a throwaway container, opens it and removes it.
set -e
case $1 in
  dnf) dnf install -y -q "$2" xorg-x11-server-Xvfb dbus-daemon ;;
  zypper) zypper -q -n install --allow-unsigned-rpm "$2" xorg-x11-server-Xvfb dbus-1-daemon ;;
esac
name=$(rpm -qp --qf '%{NAME}' "$2")
program=$(rpm -ql "$name" | grep '^/usr/bin/' | head -1)
echo "$name: $program"
if ldd "$program" | grep 'not found'; then echo "FAILED: libraries are missing"; exit 1; fi
Xvfb :9 -screen 0 1280x800x24 >/dev/null 2>&1 &
export DISPLAY=:9 HOME=/tmp/home XDG_DATA_HOME=/tmp/home/data WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
mkdir -p "$XDG_DATA_HOME"
sleep 2
$(command -v dbus-run-session) "$program" > /tmp/log 2>&1 &
app=$!
sleep 12
kill -0 $app 2>/dev/null || { echo "FAILED: it closed by itself"; cat /tmp/log; exit 1; }
[ -n "$(ls "$XDG_DATA_HOME/scormcraft")" ] || { echo "FAILED: it made no data folder"; cat /tmp/log; exit 1; }
kill $app
rpm -e "$name"
[ ! -e "$program" ] || { echo "FAILED: it wasn't removed"; exit 1; }
echo "ok: installs, opens and is removed"
