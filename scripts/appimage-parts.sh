#!/bin/sh
# scripts/appimage-parts.sh APPDIR: puts what the packager leaves out into an unpacked AppImage.
#
# WebKit draws the studio with helper programs, and plays sound and video with plug-ins. Without them
# in the AppImage it takes the computer's own, which are of another version or not there: a blank window
# (#384). Run on the x86_64 Ubuntu the AppImage was made on, so that everything is of one version.
set -eu
APPDIR=$(realpath "${1:?usage: scripts/appimage-parts.sh <unpacked AppImage>}")
SYS=/usr/lib/x86_64-linux-gnu
LIB=$APPDIR/usr/lib
KIT=webkit2gtk-4.1
PROGRAM=$(cd "$APPDIR/usr/bin" && ls | head -1)
[ -x "$APPDIR/usr/bin/$PROGRAM" ]

# The helpers only work with the very WebKit they were built with.
build() { readelf -n "$1" | sed -n 's/.*Build ID: //p'; }
WEBKIT=$LIB/lib$KIT.so.0
[ -n "$(build "$WEBKIT")" ] && [ "$(build "$WEBKIT")" = "$(build "$SYS/lib$KIT.so.0")" ] ||
  { echo "error: the WebKit in the AppImage isn't this computer's" >&2; exit 1; }

# Wayland and the graphics drivers belong together, and the drivers are always the computer's.
rm -f "$LIB"/libwayland-*

# What every Linux desktop has, and what has to fit its drivers, fonts and sound: never put in.
theirs() {
  case $1 in
    ld-linux*|libc.so*|libm.so*|libdl.so*|libpthread.so*|librt.so*|libresolv.so*|libutil.so*|libstdc++.so*|libgcc_s.so*) ;;
    libGL*|libEGL*|libOpenGL*|libgbm*|libdrm*|libwayland-*|libX11*|libxcb.so*|libxcb-dri*|libasound.so*) ;;
    libfontconfig*|libfreetype*|libharfbuzz.so*|libfribidi*|libz.so*|libexpat*|libuuid*|libgpg-error*|libgmp*|libp11-kit*|libcom_err*) ;;
    *) return 1 ;;
  esac
}
# add FILE FOLDER: a program or plug-in, and the libraries it needs that aren't in yet.
add() {
  mkdir -p "$2"
  cp -L "$1" "$2/"
  patchelf --set-rpath "\$ORIGIN/$(realpath --relative-to="$2" "$LIB")" "$2/$(basename "$1")"
  ldd "$1" | awk '$2 == "=>" && $3 ~ /^\// { print $1, $3 }' | while read -r name path; do
    if theirs "$name" || [ -e "$LIB/$name" ]; then continue; fi
    cp -L "$path" "$LIB/$name"
    patchelf --set-rpath '$ORIGIN' "$LIB/$name"
  done
}

for helper in WebKitWebProcess WebKitNetworkProcess WebKitGPUProcess; do add "$SYS/$KIT/$helper" "$LIB/$KIT"; done
add "$SYS/$KIT/injected-bundle/libwebkit2gtkinjectedbundle.so" "$LIB/$KIT/injected-bundle"
# WebKit has their folder written in it. The same number of letters, but from the folder AppRun starts in.
OLD=$SYS/$KIT
NEW=$(printf '%s' "./lib/$KIT" | awk -v n=${#OLD} '{ while (length($0) < n) $0 = (n - length($0) == 1) ? $0 "/" : "./" $0; print }')
[ ${#NEW} = ${#OLD} ]
grep -q "$OLD" "$WEBKIT"
sed -i "s#$OLD#$NEW#g" "$WEBKIT"
if grep -q "$OLD" "$WEBKIT"; then echo "error: WebKit still looks for its helpers in $OLD" >&2; exit 1; fi

# Sound and video: MP3, WAV, Ogg, Opus and WebM. Not MP4 and M4A: their decoder (FFmpeg) is under the GPL
# and patents, and a computer's own is only taken if it isn't newer than the GStreamer in here.
for plugin in alsa app audioconvert audiofx audioparsers audiorate audioresample autodetect coreelements deinterlace gio \
  icydemux id3demux interleave isomp4 matroska mpg123 multifile ogg opengl opus opusparse playback pulseaudio rtp \
  typefindfunctions videoconvertscale videofilter volume vorbis vpx wavparse; do
  if [ -e "$SYS/gstreamer-1.0/libgst$plugin.so" ]; then add "$SYS/gstreamer-1.0/libgst$plugin.so" "$LIB/gstreamer-1.0"
  else echo "note: this computer has no $plugin plug-in"; fi
done
[ -e "$LIB/gstreamer-1.0/libgstapp.so" ]
add "$SYS/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" "$LIB/gstreamer-1.0"
# Secure web pages, such as an online video on a slide.
add "$SYS/gio/modules/libgiognutls.so" "$LIB/gio-modules"

rm -f "$APPDIR/AppRun"
cat > "$APPDIR/AppRun" <<END
#!/bin/sh
# Starts SCORMCraft with the parts in this AppImage. See scripts/appimage-parts.sh.
here=\$(dirname "\$(readlink -f "\$0")")
# For an AI assistant: no window, and file names count from the folder it was started in.
[ "\${1:-}" = mcp ] && exec "\$here/usr/bin/$PROGRAM" "\$@"
export GST_PLUGIN_PATH_1_0="\$here/usr/lib/gstreamer-1.0\${GST_PLUGIN_PATH_1_0:+:\$GST_PLUGIN_PATH_1_0}"
export GST_PLUGIN_SCANNER_1_0="\$here/usr/lib/gstreamer-1.0/gst-plugin-scanner"
export GST_REGISTRY_1_0="\${XDG_CACHE_HOME:-\$HOME/.cache}/scormcraft/gstreamer.bin"
export GIO_EXTRA_MODULES="\$here/usr/lib/gio-modules\${GIO_EXTRA_MODULES:+:\$GIO_EXTRA_MODULES}"
# WebKit starts its helpers from here, so never from another folder.
cd "\$here/usr" || exit 1
exec "\$here/usr/bin/$PROGRAM" "\$@"
END
chmod +x "$APPDIR/AppRun"
