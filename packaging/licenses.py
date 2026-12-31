#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later

import json
import os
import subprocess
import sys

NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")


def files(folder):
    return sorted(f for f in os.listdir(folder) if f.upper().startswith(NAMES) and os.path.isfile(f"{folder}/{f}"))


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().strip()


target = "x86_64-unknown-linux-gnu"
command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
crates = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)["packages"]
crates = [(c, os.path.dirname(c["manifest_path"])) for c in crates if c["name"] != "rakione"]
apache = next(read(f"{d}/{f}") for c, d in crates for f in files(d) if "APACHE" in f.upper())

texts = {}  
for crate, folder in crates:
    label = f"{crate['name']} {crate['version']} ({crate['license']}) {crate['repository'] or ''}".strip()
    found = [read(f"{folder}/{f}") for f in files(folder)]
    if not found:
        
        
        if "Apache-2.0" not in (crate["license"] or ""):
            sys.exit(f"no license text for {label}")
        found = [apache]
    for text in found:
        texts.setdefault(text, []).append(label)
for title, path in [("Inter font (OFL-1.1)", "assets/Inter-LICENSE.txt")]:
    texts.setdefault(read(path), []).append(title)

print("Rakione contains the following third-party software.")
for text, users in texts.items():
    print("\n" + "=" * 79 + "\n" + "\n".join(users) + "\n" + "-" * 79 + "\n" + text)
