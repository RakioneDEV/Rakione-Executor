#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Collects the source code of the GPL, LGPL and MPL parts of the package.

    packaging/sources.py APPDIR OUT-DIR

APPDIR is the unpacked Nightcap AppImage. For every Arch package in it with such
a license, OUT-DIR/<name>/ gets Arch's build recipe at the exact version and the
source files it names, checked against its checksums. Holds nothing of Rakione
or of the Nightcap fork. Needs git and docker."""
import concurrent.futures as cf
import hashlib
import os
import re
import shutil
import subprocess
import sys

COPYLEFT = re.compile(r"GPL|MPL|EPL|CDDL")
IMAGE = "archlinux:base-devel"
ARCH = "https://gitlab.archlinux.org/archlinux/packaging/packages"
REDUCED = "https://github.com/pkgforge-dev/archlinux-pkgs-debloated.git"
LIMIT = 95 * 1024 * 1024  


def run(*command, **options):
    return subprocess.run(command, check=True, capture_output=True, text=True, **options).stdout


def packages(appdir):
    
    with open(f"{appdir}/share/licenses/PACKAGES.txt", encoding="utf-8") as f:
        entries = f.read().strip().split("\n\n")
    found = {}
    for entry in entries:
        p = dict(map(str.strip, line.split(":", 1)) for line in entry.splitlines())
        if COPYLEFT.search(p["Licenses"].replace("AOMPL", "")):
            found[p["Base"]] = p["Version"]
    
    for name, program in [("bash", "bash"), ("bubblewrap", "bwrap"), ("xdg-dbus-proxy", "xdg-dbus-proxy")]:
        text = run(f"{appdir}/bin/{program}", "--version")
        version = re.search(r"\d+(\.\d+)+", text).group()
        tags = re.findall(r"refs/tags/(\S+)", run("git", "ls-remote", "--tags", "--refs", f"{ARCH}/{name}.git", f"{version}-*"))
        found[name] = max(tags, key=lambda t: float(t.rsplit("-", 1)[1]))
    return found


def recipe(out, name, version):
    folder = f"{out}/{name}"
    if not os.path.exists(f"{folder}/PKGBUILD"):
        shutil.rmtree(folder, ignore_errors=True)
        tag = version.replace(":", "-")
        run("git", "-c", "advice.detachedHead=false", "clone", "-q", "--depth=1", "--branch", tag, f"{ARCH}/{name}.git", folder)
        shutil.rmtree(f"{folder}/.git")


def read_recipes(out):
    
    if all(os.path.exists(f"{out}/{d}/.SRCINFO") for d in os.listdir(out) if os.path.exists(f"{out}/{d}/PKGBUILD")):
        return
    script = 'for d in /w/*/; do cd "$d"; [ ! -f PKGBUILD ] || [ -f .SRCINFO ] || { makepkg --printsrcinfo > .new && mv .new .SRCINFO; } || exit 1; done'
    run("docker", "run", "--rm", "--network=none", "--user", f"{os.getuid()}:{os.getgid()}", "-e", "HOME=/tmp", "-v", f"{out}:/w", IMAGE, "bash", "-c", script)


def git_source(url, name, folder):
    url, _, fragment = url.removeprefix("git+").partition("#")
    url = url.partition("?")[0]
    ref = fragment.partition("?")[0].partition("=")[2] or "HEAD"
    target = f"{folder}/{name or os.path.basename(url).removesuffix('.git')}.tar.xz"
    if os.path.exists(target):
        return target
    work = f"{folder}/.git-work"
    shutil.rmtree(work, ignore_errors=True)
    run("git", "init", "-q", work)
    try:
        run("git", "-C", work, "fetch", "-q", "--depth=1", url, ref)
    except subprocess.CalledProcessError:
        
        run("git", "-C", work, "fetch", "-q", "--filter=blob:none", url, "+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*")
        run("git", "-C", work, "update-ref", "FETCH_HEAD", run("git", "-C", work, "rev-parse", f"{ref}^{{commit}}").strip())
    commit = run("git", "-C", work, "rev-parse", "FETCH_HEAD^{commit}").strip()
    top = os.path.basename(target).removesuffix(".tar.xz")
    archive = subprocess.Popen(["git", "-C", work, "archive", f"--prefix={top}/", commit], stdout=subprocess.PIPE)
    with open(target + ".part", "wb") as f:
        subprocess.run(["xz", "-6", "-T2"], stdin=archive.stdout, stdout=f, check=True)
    if archive.wait():
        raise RuntimeError(f"git archive failed for {url}")
    os.rename(target + ".part", target)
    shutil.rmtree(work)
    with open(f"{folder}/GIT-SOURCES.txt", "a", encoding="utf-8") as f:
        f.write(f"{os.path.basename(target)}: {url} commit {commit} ({ref})\n")
    return target


def web_source(url, name, folder, sums):
    target = f"{folder}/{name or os.path.basename(url)}"
    if not os.path.exists(target):
        run("curl", "-sfL", "--retry", "3", "--max-time", "900", "-o", target + ".part", url)
        os.rename(target + ".part", target)
    checks = [(kind, want) for kind, want in sums if want != "SKIP"]
    for kind, want in checks:
        algorithm = "blake2b" if kind == "b2" else kind
        with open(target, "rb") as f:
            if hashlib.file_digest(f, algorithm).hexdigest() != want:
                os.remove(target)
                raise RuntimeError(f"wrong checksum: {url}")
    return target


def fetch(out, name, version):
    folder = f"{out}/{name}"
    with open(f"{folder}/.SRCINFO", encoding="utf-8") as f:
        pairs = [tuple(map(str.strip, line.split(" =", 1))) for line in f if " =" in line]
    listed = dict(pairs)
    epoch = f"{listed['epoch']}:" if "epoch" in listed else ""
    if not re.fullmatch(re.escape(f"{epoch}{listed['pkgver']}-{listed['pkgrel']}") + r"(\.\d+)?", version):
        return [f"{name}: .SRCINFO is not for {version}"]
    problems = []
    for suffix in ("", "_x86_64"):
        sources = [v for k, v in pairs if k == f"source{suffix}"]
        sums = {k[: -len(f"sums{suffix}")]: [] for k, _ in pairs if re.fullmatch(rf"(sha\d+|b2|md5)sums{suffix}", k)}
        for k, v in pairs:
            kind = k[: -len(f"sums{suffix}")] if k.endswith(f"sums{suffix}") else None
            if kind in sums:
                sums[kind].append(v)
        for i, source in enumerate(sources):
            label, _, url = source.rpartition("::")
            if "://" not in url:
                continue  
            try:
                if url.startswith("git+"):
                    git_source(url, label, folder)
                else:
                    web_source(url, label, folder, [(k, v[i]) for k, v in sums.items() if len(v) == len(sources)])
            except (subprocess.CalledProcessError, RuntimeError, OSError) as e:
                detail = getattr(e, "stderr", "") or str(e)
                problems.append(f"{name}: {url}: {detail.strip()[-200:]}")
    return problems


def ffmpeg(appdir, out):
    
    folder = f"{out}/ffmpeg"
    os.makedirs(folder, exist_ok=True)
    notes = f"{appdir}/share/licenses/ffmpeg-lgpl/README.txt"
    with open(notes, encoding="utf-8") as f:
        text = f.read()
    web_source(re.search(r"Source: (\S+)", text)[1], "", folder, [("sha256", re.search(r"SHA-256: (\w+)", text)[1])])
    shutil.copy(notes, folder)


def split_large(out):
    for folder, _, files in os.walk(out):
        for f in files:
            path = f"{folder}/{f}"
            if os.path.getsize(path) > LIMIT:
                run("split", "-b", str(LIMIT), "-d", path, path + ".part")
                os.remove(path)
                print(f"split {path}: join with cat {f}.part* > {f}")


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    appdir, out = map(os.path.realpath, sys.argv[1:])
    os.makedirs(out, exist_ok=True)
    found = packages(appdir)
    with cf.ThreadPoolExecutor(6) as pool:
        list(pool.map(lambda p: recipe(out, *p), found.items()))
        read_recipes(out)
        problems = sum(pool.map(lambda p: fetch(out, *p), found.items()), [])
    ffmpeg(appdir, out)
    if not os.path.exists(f"{out}/reduced-packages"):
        
        run("git", "clone", "-q", "--depth=1", REDUCED, f"{out}/reduced-packages")
        shutil.rmtree(f"{out}/reduced-packages/.git")
    if problems:
        sys.exit("not complete:\n" + "\n".join(problems))
    split_large(out)
    with open(f"{out}/VERSIONS.txt", "w", encoding="utf-8") as f:
        f.writelines(f"{name} {version}\n" for name, version in sorted(found.items()))
    print(f"{len(found)} packages in {out}")


main()
