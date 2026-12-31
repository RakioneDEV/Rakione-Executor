#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
[ $# = 3 ] || { echo "usage: $0 KEY-FILE VERSION ARCHIVE" >&2; exit 2; }
echo "$2" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || { echo "version must look like 0.9.0" >&2; exit 2; }
NAME="$(basename "$3")"
echo "$NAME" | grep -Eqx '[A-Za-z0-9][A-Za-z0-9._-]*' || { echo "bad archive name: $NAME" >&2; exit 2; }
DIR="$(cd "$(dirname "$3")" && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
SUM="$(sha256sum < "$3" | cut -d' ' -f1)"
printf '{"version":"%s","file":"%s","size":%s,"sha256":"%s"}\n' "$2" "$NAME" "$(stat -c %s "$3")" "$SUM" > "$TMP/json"
openssl pkeyutl -sign -rawin ${KEY_PASSPHRASE+-passin env:KEY_PASSPHRASE} -inkey "$1" -in "$TMP/json" -out "$TMP/sig"
[ "$(stat -c %s "$TMP/sig")" = 64 ] || { echo "signing failed" >&2; exit 1; }
cat "$TMP/sig" "$TMP/json" > "$DIR/release.bin"
cat "$TMP/json"
