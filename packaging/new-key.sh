#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
[ $# = 1 ] || { echo "usage: $0 NEW-KEY-FILE" >&2; exit 2; }
PUB="$(dirname "$0")/../src/bin/release.pub"
[ ! -e "$1" ] || { echo "$1 exists already" >&2; exit 1; }
[ ! -s "$PUB" ] || { echo "the repo already has a release key: $PUB" >&2; exit 1; }
umask 077
openssl genpkey -algorithm ed25519 -aes256 -out "$1"
echo "Enter the passphrase again to write the public key."
HEX="$(openssl pkey -in "$1" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n')"
[ ${#HEX} = 64 ] || { echo "could not read the public key" >&2; exit 1; }
echo "$HEX" > "$PUB"
chmod 644 "$PUB"
echo "Private key: $1 (back it up)"
echo "Public key:  $PUB (commit it)"
