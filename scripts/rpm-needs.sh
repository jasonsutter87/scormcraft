#!/bin/sh
# scripts/rpm-needs.sh PROGRAM: the libraries PROGRAM needs, as settings for the .rpm, to add to
# apps/studio/Dioxus.toml once the .deb is made (Dioxus gives both the same list). They are named by
# the library and not the package, as Fedora and openSUSE call their packages differently.
set -e
echo
echo "[bundle.deb]"
echo "depends = ["
objdump -p "$1" | awk '$1 == "NEEDED" && $2 !~ /^ld-linux/ { print "  \"" $2 "()(64bit)\"," }' | sort -u
glibc=$(objdump -T "$1" | grep -o 'GLIBC_2\.[0-9]*' | sort -uV | tail -1)
echo "  \"libc.so.6($glibc)(64bit)\","
echo "]"
