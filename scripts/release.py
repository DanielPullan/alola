#!/usr/bin/env python3
"""Makes the archives of a release. .github/workflows/release.yml runs it, and it
runs on a computer too. It needs Python 3.9, and cargo for `build`.

    release.py version [--tag TAG]    prints the version; a tag has to be it
    release.py build --target T       builds the program and prints where it is
    release.py check PROGRAM          tries it on a small site
    release.py pack --target T --program PROGRAM --out DIR
    release.py web --out DIR          packs the page in web/dist
    release.py sums --dir DIR         writes SHA256SUMS, if all archives are there

It publishes nothing. With the same Python, the same files and the same commit
give the same archives.
"""

import argparse
import base64
import gzip
import hashlib
import io
import os
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# The name of each system, and what its program has to be made for.
SYSTEMS = {
    "x86_64-unknown-linux-musl": ("linux-x86_64", "linux", 62),
    "aarch64-unknown-linux-musl": ("linux-arm64", "linux", 183),
    "aarch64-apple-darwin": ("macos-arm64", "macos", 0x0100000C),
    "x86_64-apple-darwin": ("macos-x86_64", "macos", 0x01000007),
    "x86_64-pc-windows-msvc": ("windows-x86_64", "windows", 0x8664),
    "aarch64-pc-windows-msvc": ("windows-arm64", "windows", 0xAA64),
}
WEB = "web-page"

# The licences that every archive has, besides those of the Rust library.
NOTICES = ["LICENSE", "THIRD-PARTY-LICENSES.txt"]
RUST_HEADING = b"Copyright notices for The Rust Standard Library</h1>"


def fail(message):
    sys.exit(f"release.py: {message}")


def version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    package = text.split("\n[package]\n", 1)[-1].split("\n[", 1)[0]
    found = re.search(r'^version = "([0-9A-Za-z.+-]+)"$', package, re.M)
    return found[1] if found else fail("Cargo.toml has no version of the package")


def folder_name(system):
    return f"alola-{version()}-{system}"


def archive_name(system):
    # Windows opens a .zip without another program.
    ending = "zip" if system.startswith("windows-") else "tar.gz"
    return f"{folder_name(system)}.{ending}"


def program_name(target):
    return "alola.exe" if SYSTEMS[target][1] == "windows" else "alola"


def check_tag(tag):
    if tag is not None and tag != f"v{version()}":
        fail(f"the tag {tag!r} doesn't fit the version in Cargo.toml, which is {version()}. "
             f"Its tag is v{version()}")


def sysroot():
    return subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()


def cargo_home():
    return os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")


def build(target):
    """Builds the program without the paths of this computer in it."""
    # Of two prefixes that fit, the last one counts.
    remapped = [(os.path.expanduser("~"), "/builder"), (sysroot(), "/rust"),
                (cargo_home(), "/cargo"), (str(ROOT), "/alola")]
    environment = dict(os.environ)
    flags = [f"--remap-path-prefix={path}={name}" for path, name in remapped]
    if SYSTEMS[target][1] == "windows":
        # The C library goes into the program, so that nothing has to be installed. And
        # the linker would write down the place of the file for debuggers.
        flags += ["-Ctarget-feature=+crt-static", "-Clink-arg=/PDBALTPATH:%_PDB%"]
    environment["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    environment["CARGO_PROFILE_RELEASE_STRIP"] = "true"
    command = ["cargo", "build", "--locked", "--release", "--bin", "alola", "--target", target]
    if subprocess.run(command, cwd=ROOT, env=environment, stdout=sys.stderr).returncode != 0:
        fail("cargo build failed")
    folder = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    # With `/` on Windows too, as a shell there reads it.
    print((folder / target / "release" / program_name(target)).as_posix())


def try_it(program, *arguments):
    """Runs the program, which has to succeed, and returns what it printed."""
    try:
        run = subprocess.run([str(program), *map(str, arguments)], capture_output=True,
                             encoding="utf-8", timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        fail(f"`{arguments[0]}` of {program} didn't run: {error}")
    if run.returncode != 0:
        fail(f"`{arguments[0]}` of {program} failed with {run.returncode}:\n{run.stderr}")
    return run.stdout


def write(folder, files):
    for name, text in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode())


def files_of(folder):
    return {path.relative_to(folder).as_posix(): path.read_bytes()
            for path in sorted(folder.rglob("*")) if path.is_file()}


def check(program):
    """--version, `build` and `convert` of a small site."""
    program = Path(program).resolve()
    said = try_it(program, "--version")
    if said.replace("\r\n", "\n") != f"alola {version()}\n":
        fail(f"--version says {said!r}, not alola {version()}")
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        site, out, copy, again = (folder / name for name in ["site", "out", "copy", "again"])
        write(site, {
            "config/config.yml": "site_title: Small site\n",
            "content/index.md": "---\nTitle: Home\n---\nSome **bold** words.\n",
            "content/about.md": "---\nTitle: About\n---\nAbout us.\n",
            "themes/default/index.twig":
                "<!doctype html>\n<title>{{ meta.title }} | {{ site_title }}</title>\n{{ content }}\n",
            "index.php": "<?php // Pico\n",
        })
        try_it(program, "build", "--root", site, "--out", out)
        made = files_of(out) if out.is_dir() else {}
        for name, part in [("index.html", b"<strong>bold</strong>"),
                           ("about/index.html", b"<title>About | Small site</title>")]:
            if part not in made.get(name, b""):
                fail(f"`build` didn't make {name} as it should")
        try_it(program, "convert", "--root", site, "--out", copy)
        copied = files_of(copy) if copy.is_dir() else {}
        if "content/index.md" not in copied or "index.php" in copied:
            fail("`convert` didn't copy the site without Pico's program")
        try_it(program, "build", "--root", copy, "--out", again)
        if files_of(again) != made:
            fail("`build` of the copy that `convert` made gives other files")
    print(f"{program.name} {version()}: --version, build and convert are as they should be")


def check_paths(content, name, advice):
    """That it says nothing of where it was made."""
    folders = [os.path.expanduser("~"), cargo_home()]
    marks = [f"{folder.rstrip('/')}/" for folder in folders if folder.rstrip("/")]
    # The folder of the sources can be as short as /src, which is in the paths of
    # crates too. So look for what is in it.
    marks += [f"{ROOT}/src/", f"{ROOT}/target/", "/Users/", "/home/"]
    # Windows writes paths in both ways.
    marks += [mark.replace("/", "\\") for mark in marks]
    marks += [mark.replace("\\", "/") for mark in marks if "\\" in mark]
    for mark in dict.fromkeys(marks):
        if mark.encode() in content:
            fail(f"{name} holds the path {mark}. {advice}")


def engine_of(page):
    """The program in the page, which web/build.mjs packs into its text."""
    for found in re.findall(rb"[A-Za-z0-9+/]{100,}={0,2}", page):
        try:
            content = zlib.decompress(base64.b64decode(found), -zlib.MAX_WBITS)
        except (ValueError, zlib.error):
            continue
        if content.startswith(b"\0asm"):
            return content
    fail("index.html has no program in it")


def libraries_of(content, table, magic):
    """The names of the DLLs that a program for Windows asks for. `table` is where its
    optional header starts."""
    sections, = struct.unpack_from("<H", content, table - 18)
    size, = struct.unpack_from("<H", content, table - 4)
    if magic != 0x20B:
        return None
    places = [struct.unpack_from("<IIII", content, table + size + 40 * i + 8) for i in range(sections)]

    def at(address):
        for length, start, raw_length, raw in places:
            if start <= address < start + max(length, raw_length):
                return address - start + raw
        fail("the program names a place that it doesn't have")

    names = []
    # The second and the fourteenth entry: DLLs loaded at the start, and those loaded later.
    for entry, step, name_at in [(1, 20, 12), (13, 32, 4)]:
        address, length = struct.unpack_from("<II", content, table + 112 + 8 * entry)
        if not address:
            continue
        place = at(address)
        while name := struct.unpack_from("<I", content, place + name_at)[0]:
            start = at(name)
            names.append(content[start:content.index(b"\0", start)].decode("ascii").lower())
            place += step
    return names


def check_windows_program(path, target, content, machine):
    start, = struct.unpack_from("<I", content, 0x3C)
    if content[:2] != b"MZ" or content[start:start + 4] != b"PE\0\0" or \
            struct.unpack_from("<H", content, start + 4)[0] != machine:
        fail(f"{path} is not made for {target}")
    table = start + 24
    names = libraries_of(content, table, struct.unpack_from("<H", content, table)[0])
    if names is None:
        fail(f"{path} is not made for {target}")
    # These come with Visual C++, and not with each Windows.
    extra = [name for name in names if re.match(r"(vcruntime|msvcp|api-ms-win-crt-|ucrtbase)", name)]
    if extra:
        fail(f"{path} is not static, as it needs {', '.join(extra)}")


def check_program(path, target):
    """That it is for this system, and says nothing of where it was built."""
    _, system, machine = SYSTEMS[target]
    content = Path(path).read_bytes()
    try:
        if system == "windows":
            check_windows_program(path, target, content, machine)
            fits = True
        elif system == "linux":
            fits = content[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<H", content, 18)[0] == machine
        else:
            fits = struct.unpack_from("<II", content) == (0xFEEDFACF, machine)
        if not fits:
            fail(f"{path} is not made for {target}")
        if system == "linux":
            # A program that asks for a loader needs the libraries of its system.
            table, = struct.unpack_from("<Q", content, 32)
            size, count = struct.unpack_from("<HH", content, 54)
            if any(struct.unpack_from("<I", content, table + i * size)[0] == 3 for i in range(count)):
                fail(f"{path} is not static")
    except (struct.error, ValueError):
        fail(f"{path} is not made for {target}")
    check_paths(content, path, "Build it with `release.py build`")
    return content


def time_of_sources():
    """What the files in the archives are dated: the time of the commit."""
    given = os.environ.get("SOURCE_DATE_EPOCH")
    if given:
        return int(given)
    try:
        run = subprocess.run(["git", "log", "-1", "--format=%ct"], cwd=ROOT, capture_output=True, text=True)
        return int(run.stdout)
    except (OSError, ValueError):
        fail("git can't tell the time of the commit, so set SOURCE_DATE_EPOCH to the time for the files")


def read(path):
    try:
        return Path(path).read_bytes()
    except OSError as error:
        fail(f"can't read {path}: {error.strerror}")


def packed_tar(folder, files, seconds):
    packed = io.BytesIO()
    # No name and no time of its own in the gzip header.
    with gzip.GzipFile(filename="", mode="wb", fileobj=packed, mtime=0) as zipped:
        with tarfile.open(fileobj=zipped, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name, content, mode in files:
                entry = tarfile.TarInfo(f"{folder}/{name}")
                entry.size, entry.mode, entry.mtime = len(content), mode, seconds
                tar.addfile(entry, io.BytesIO(content))
    return packed.getvalue()


def packed_zip(folder, files, seconds):
    packed = io.BytesIO()
    # A .zip has no time zone, and no year before 1980.
    date = max(time.gmtime(seconds)[:6], (1980, 1, 1, 0, 0, 0))
    with zipfile.ZipFile(packed, "w", zipfile.ZIP_DEFLATED) as zipped:
        for name, content, mode in files:
            entry = zipfile.ZipInfo(f"{folder}/{name}", date)
            entry.compress_type = zipfile.ZIP_DEFLATED
            # The same on every system: made on Unix, an ordinary file with these rights.
            entry.create_system, entry.external_attr = 3, (0o100000 | mode) << 16
            zipped.writestr(entry, content)
    return packed.getvalue()


def archive(out, system, files, rust_copyright):
    """One .tar.gz or .zip with one folder in it. `files` are name, bytes and mode."""
    copyright = rust_copyright or Path(sysroot(), "share/doc/rust/COPYRIGHT-library.html")
    notices = read(copyright)
    if RUST_HEADING not in notices:
        fail(f"{copyright} isn't the COPYRIGHT-library.html of Rust")
    files = [*files, ("COPYRIGHT-library.html", notices, 0o644)]
    files += [(name, read(ROOT / name), 0o644) for name in NOTICES]
    pack_all = packed_zip if archive_name(system).endswith(".zip") else packed_tar
    packed = pack_all(folder_name(system), sorted(files), time_of_sources())
    out.mkdir(parents=True, exist_ok=True)
    (out / archive_name(system)).write_bytes(packed)
    print(out / archive_name(system))


def pack(target, program, out, rust_copyright):
    files = [(program_name(target), check_program(program, target), 0o755),
             ("README.md", read(ROOT / "scripts" / "release-readme.md"), 0o644)]
    archive(out, SYSTEMS[target][0], files, rust_copyright)


def web(dist, out, rust_copyright):
    files = [(name, read(dist / name), 0o644) for name in ["index.html", "_headers", "nginx.conf"]]
    for name, content, _ in files:
        advice = "Build the page with web/build-engine.sh and web/build.mjs"
        check_paths(content, name, advice)
        if name == "index.html":
            check_paths(engine_of(content), "the program in index.html", advice)
    files.append(("README.md", read(ROOT / "scripts" / "release-readme-web.md"), 0o644))
    archive(out, WEB, files, rust_copyright)


def sums(folder):
    wanted = sorted(archive_name(system) for system in [*(s for s, _, _ in SYSTEMS.values()), WEB])
    found = sorted(path.name for path in folder.iterdir() if path.name != "SHA256SUMS")
    if found != wanted:
        missing = ", ".join(sorted(set(wanted) - set(found))) or "none"
        others = ", ".join(sorted(set(found) - set(wanted))) or "none"
        fail(f"{folder} doesn't hold the archives of a release. Missing: {missing}. Not one of them: {others}")
    lines = [f"{hashlib.sha256(read(folder / name)).hexdigest()}  {name}\n" for name in wanted]
    (folder / "SHA256SUMS").write_bytes("".join(lines).encode())
    print("".join(lines), end="")


def main():
    # A shell on Windows would take the `\r` for a part of what is printed.
    sys.stdout.reconfigure(newline="\n")
    parser = argparse.ArgumentParser(description="Makes the archives of a release.")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version").add_argument("--tag")
    commands.add_parser("build").add_argument("--target", required=True, choices=SYSTEMS)
    commands.add_parser("check").add_argument("program")
    packing = commands.add_parser("pack")
    packing.add_argument("--target", required=True, choices=SYSTEMS)
    packing.add_argument("--program", required=True)
    page = commands.add_parser("web")
    page.add_argument("--dist", type=Path, default=ROOT / "web" / "dist")
    for command in [packing, page]:
        command.add_argument("--out", type=Path, required=True)
        command.add_argument("--rust-copyright", type=Path,
                             help="by default the one of the rustc that is used here")
    commands.add_parser("sums").add_argument("--dir", type=Path, required=True)
    given = parser.parse_args()
    if given.command == "version":
        check_tag(given.tag)
        print(version())
    elif given.command == "build":
        build(given.target)
    elif given.command == "check":
        check(given.program)
    elif given.command == "pack":
        pack(given.target, given.program, given.out, given.rust_copyright)
    elif given.command == "web":
        web(given.dist, given.out, given.rust_copyright)
    else:
        sums(given.dir)


if __name__ == "__main__":
    main()
