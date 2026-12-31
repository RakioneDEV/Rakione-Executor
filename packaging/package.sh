#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
[ $# = 5 ] || { echo "usage: $0 VERSION RAKIONE-DIR NIGHTCAP-APPIMAGE DECOMPILER-DIR OUT-DIR" >&2; exit 2; }
HERE="$(cd "$(dirname "$0")" && pwd)"
VERSION="$1"
echo "$VERSION" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || { echo "version must look like 0.9.0" >&2; exit 2; }
RAKIONE="$(realpath "$2")"; APPIMAGE="$(realpath "$3")"; DECOMPILER="$(realpath "$4")"
mkdir -p "$5"; OUT="$(realpath "$5")"
WORK="$(mktemp -d "$OUT/.work.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

R="$WORK/release"; mkdir -p "$R/licenses"
install -m755 "$RAKIONE/ui" "$RAKIONE/rakione" "$RAKIONE/rakione-mcp" "$DECOMPILER/rakione-decompiler" "$R/"
install -m644 "$RAKIONE/librakione.so" "$R/"
install -m644 "$RAKIONE/THIRD-PARTY-LICENSES.txt" "$R/licenses/rakione.txt"
install -m644 "$DECOMPILER/LICENSE.txt" "$R/licenses/decompiler.txt"
install -m644 "$HERE/../LICENSE" "$R/LICENSE"
install -m644 "$HERE/../NOTICE" "$R/NOTICE"

chmod +x "$APPIMAGE"
(cd "$WORK" && "$APPIMAGE" --appimage-extract >/dev/null)
mv "$WORK/AppDir" "$R/nightcap"
rm -rf "$WORK/squashfs-root"
strings -a "$R/nightcap/lib/"libavcodec.so.*.*.* | grep -Fxq "libavcodec license: LGPL version 2.1 or later" || {
    echo "the FFmpeg in this AppImage is not the LGPL build" >&2
    exit 1
}
for lib in x264 x265 xvidcore pci; do
    if ls "$R/nightcap/lib/lib$lib.so"* 2>/dev/null; then echo "GPL library in this AppImage" >&2; exit 1; fi
done
install -m644 "$HERE/../assets/licenses/nightcap-apache-2.0.txt" "$R/licenses/nightcap.txt"
ln -s ../nightcap/share/licenses "$R/licenses/nightcap-libraries"
[ -s "$R/licenses/nightcap-libraries/PACKAGES.txt" ] || { echo "this AppImage has no library licenses" >&2; exit 1; }
TEXTS="$HERE/../assets/licenses/nightcap-libraries"
cp -r "$TEXTS/." "$R/nightcap/share/licenses/"
MISSING="$R/nightcap/share/licenses/MISSING.txt"
if [ -f "$MISSING" ]; then
    while read -r file _; do
        [ -z "$file" ] || [ -s "$R/nightcap/share/licenses/$file" ] || { echo "no license text for $file" >&2; exit 1; }
    done < "$MISSING"
    rm "$MISSING"
fi
cat > "$R/nightcap/mocktail" <<'W'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/AppRun" "$@"
W
chmod 755 "$R/nightcap/mocktail"

if find "$R" -type l -lname '/*' | grep .; then echo "absolute links in the package" >&2; exit 1; fi
if grep -aqE 'RAKIONE_(SIGPROBE|CAPPROBE|DEBUG)|luaL_checklstring|\(rva ' "$R/librakione.so"; then
    echo "librakione.so has developer logs or offsets: build it with \"Public build\" ticked" >&2
    exit 1
fi
if grep -haoE '/home/[A-Za-z0-9._-]+/' "$R"/ui "$R"/rakione* "$R"/librakione.so; then
    echo "personal paths in the package" >&2
    exit 1
fi

NAME="rakione-$VERSION-x86_64.tar.gz"
tar -C "$R" --sort=name --owner=0 --group=0 --numeric-owner --mtime='2026-01-01 00:00Z' -cf - . | gzip -9n > "$WORK/$NAME"
[ "$(stat -c %s "$WORK/$NAME")" -lt 512000000 ] || { echo "the archive is over 512 MB" >&2; exit 1; }
PACKED="$WORK/$NAME"
NAME="rakione-$VERSION-$(sha256sum < "$PACKED" | cut -c1-8)-x86_64.tar.gz"
mv "$PACKED" "$OUT/$NAME"

tar -C "$RAKIONE" --owner=0 --group=0 --numeric-owner --mtime='2026-01-01 00:00Z' --mode=755 -cf - rakione | gzip -9n > "$WORK/installer"
SUM="$(sha256sum < "$WORK/installer" | cut -d' ' -f1)"
INSTALLER="rakione-$VERSION-$(echo "$SUM" | cut -c1-8)-installer.tar.gz"
mv "$WORK/installer" "$OUT/$INSTALLER"
sed -e "s/@FILE@/$INSTALLER/" -e "s/@SHA256@/$SUM/" "$HERE/install.sh.in" > "$OUT/install.sh"
(cd "$OUT" && sha256sum "$NAME" "$INSTALLER" install.sh > SHA256SUMS)
ls -l "$OUT"
