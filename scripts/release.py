#!/usr/bin/env python3
"""Makes the archives of a release. .github/workflows/release.yml runs it, and it
runs on a computer too. It needs Python 3.9, and cargo for `build`.

    release.py version [--tag TAG]    prints the version; a tag has to be it
    release.py build --target T       builds the program and prints where it is
    release.py check PROGRAM          tries it on a small site
    release.py pack --target T --program PROGRAM --out DIR
    release.py build --app, check --app, pack --app
                                      the same with the app for writing, alola-admin
    release.py web --out DIR          packs the page in web/dist
    release.py sums --dir DIR         writes SHA256SUMS, if all archives are there

The app for a Mac can only be built and packed on one, with Apple's command line
tools. It publishes nothing. With the same Python, the same files and the same commit
give the same archives.
"""

import argparse
import base64
import gzip
import hashlib
import io
import json
import math
import os
import plistlib
import queue
import re
import signal
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.error
import urllib.request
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

# The app for writing. Its name for people is NAME in admin/src/lib.rs.
APP = "alola-admin"
APP_NAME = "Alola Admin"
# macOS keeps what a person has allowed under this, so it has to stay.
APP_ID = "io.github.danielpullan.alola-admin"
# The oldest macOS that Rust's programs for Apple's chip run on.
OLDEST_MACOS = "11.0"
BOAT = "starter/assets/icon.svg"

# The licences that every archive has, besides those of the Rust library.
NOTICES = ["LICENSE", "THIRD-PARTY-LICENSES.txt"]
RUST_HEADING = b"Copyright notices for The Rust Standard Library</h1>"


def fail(message):
    sys.exit(f"release.py: {message}")


def version(crate="."):
    text = (ROOT / crate / "Cargo.toml").read_text(encoding="utf-8")
    package = f"\n{text}".split("\n[package]\n", 1)[-1].split("\n[", 1)[0]
    found = re.search(r'^version = "([0-9A-Za-z.+-]+)"$', package, re.M)
    return found[1] if found else fail("Cargo.toml has no version of the package")


def folder_name(system, program="alola"):
    # `alola update` looks for `alola-VERSION-SYSTEM`, so the app has a name of its own.
    return f"{program}-{version()}-{system}"


def archive_name(system, program="alola"):
    # Windows opens a .zip without another program, and an app for a Mac usually is in one.
    is_zip = system.startswith("windows-") or (program == APP and system.startswith("macos-"))
    return f"{folder_name(system, program)}.{'zip' if is_zip else 'tar.gz'}"


def program_name(target, program="alola"):
    return f"{program}.exe" if SYSTEMS[target][1] == "windows" else program


def check_tag(tag):
    if tag is not None and tag != f"v{version()}":
        fail(f"the tag {tag!r} doesn't fit the version in Cargo.toml, which is {version()}. "
             f"Its tag is v{version()}")
    if version("admin") != version():
        fail(f"admin/Cargo.toml has the version {version('admin')}, and Cargo.toml has {version()}")


def sysroot():
    return subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()


def cargo_home():
    return os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")


def build(target, program="alola"):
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
    # One at a time, as `alola` would get what only the app needs if both were built at once.
    package = [] if program == "alola" else ["-p", program]
    command = ["cargo", "build", "--locked", "--release", *package, "--bin", program, "--target", target]
    if subprocess.run(command, cwd=ROOT, env=environment, stdout=sys.stderr).returncode != 0:
        fail("cargo build failed")
    folder = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    path = folder / target / "release" / program_name(target, program)
    if program == APP and SYSTEMS[target][1] == "macos":
        build_starter(target, path.with_name(APP_NAME))
    # With `/` on Windows too, as a shell there reads it.
    print(path.as_posix())


def build_starter(target, out):
    """What a double click starts on a Mac. It is put beside the program."""
    command = ["clang", "-arch", "arm64" if target.startswith("aarch64") else "x86_64",
               f"-mmacosx-version-min={OLDEST_MACOS}", "-Os", "-fobjc-arc", "-Wall", "-Wextra",
               "-Wno-unused-parameter", "-Wno-arc-retain-cycles", "-Werror", "-framework", "Cocoa", "-o", str(out), "admin/mac/start.m"]
    try:
        done = subprocess.run(command, cwd=ROOT, stdout=sys.stderr).returncode == 0
    except OSError as error:
        fail(f"clang doesn't run: {error}")
    if not done:
        fail("clang failed")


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


SMALL_SITE = {
    "config/config.yml": "site_title: Small site\n",
    "content/index.md": "---\nTitle: Home\n---\nSome **bold** words.\n",
    "content/about.md": "---\nTitle: About\n---\nAbout us.\n",
    "themes/default/index.twig":
        "<!doctype html>\n<title>{{ meta.title }} | {{ site_title }}</title>\n{{ content }}\n",
    "index.php": "<?php // Pico\n",
}


def check(program):
    """--version, `build` and `convert` of a small site."""
    program = Path(program).resolve()
    said = try_it(program, "--version")
    if said.replace("\r\n", "\n") != f"alola {version()}\n":
        fail(f"--version says {said!r}, not alola {version()}")
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        site, out, copy, again = (folder / name for name in ["site", "out", "copy", "again"])
        write(site, SMALL_SITE)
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


def started(program, site, state):
    """Starts the app, and returns it with the address that it says."""
    options = {}
    if os.name == "nt":
        # So that only this program is told to stop.
        options["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    app = subprocess.Popen(
        [str(program), "--no-browser", "--folder", str(site)], stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, encoding="utf-8", env=dict(os.environ, ALOLA_ADMIN_STATE=str(state)), **options)
    lines = queue.Queue()

    def listen():
        for line in app.stdout:
            lines.put(line)
        lines.put("")

    threading.Thread(target=listen, daemon=True).start()
    try:
        while line := lines.get(timeout=60):
            if found := re.search(r"(http://127\.0\.0\.1:\d+)/#(\w+)", line):
                return app, found[1], found[2]
    except queue.Empty:
        pass
    app.kill()
    fail(f"{program} doesn't say its address")


def check_app(program):
    """--version, the page, a site and its preview, that nobody else gets in, and the end."""
    program = Path(program).resolve()
    if program.name == APP_NAME:
        name = APP_NAME
    else:
        name = program.name
        said = try_it(program, "--version")
        if said.replace("\r\n", "\n") != f"{APP} {version()}\n":
            fail(f"--version says {said!r}, not {APP} {version()}")
    # No proxy, whatever the system has.
    browser = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def ask(address, body=None, **headers):
        body = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(address, body, headers, method="PUT" if body else "GET")
        try:
            with browser.open(request, timeout=60) as answer:
                return answer.status, answer.read()
        except urllib.error.HTTPError as error:
            return error.code, error.read()
        except OSError as error:
            fail(f"{name} doesn't answer: {error}")

    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        site = folder / "site"
        write(site, SMALL_SITE)
        before = files_of(site)
        app, address, secret = started(program, site, folder / "state")
        try:
            if ask(f"{address}/")[0] != 200:
                fail(f"{name} doesn't show its page")
            if ask(f"{address}/api/start")[0] != 403:
                fail(f"{name} answers without the secret")
            headers = {"X-Alola-Admin": secret}
            status, said = ask(f"{address}/api/start", **headers)
            start = json.loads(said)
            if (status, start.get("version")) != (200, version()) or not start.get("open"):
                fail(f"{name} didn't open the site: {said!r}")
            headers["X-Alola-Site"] = start["open"]["id"]
            status, said = ask(f"{address}/api/preview", {"file": "index.md", "text": "Some *new* words."}, **headers)
            if status != 200 or b"<em>new</em>" not in ask(json.loads(said)["url"])[1]:
                fail(f"{name} doesn't show the preview of a text: {said!r}")
            if files_of(site) != before:
                fail(f"{name} changed the site without being asked")
            app.send_signal(signal.CTRL_BREAK_EVENT if os.name == "nt" else signal.SIGTERM)
            try:
                code = app.wait(30)
            except subprocess.TimeoutExpired:
                fail(f"{name} doesn't end")
            if code != 0:
                fail(f"{name} ended with {code}")
        finally:
            if app.poll() is None:
                app.kill()
                app.wait()
    print(f"{name} {version()}: the page, a preview and the end are as they should be")
    starter = program.with_name(APP_NAME)
    if program != starter and starter.is_file():
        check_app(starter)


def check_paths(content, name, advice):
    """That it says nothing of where it was made."""
    folders = [os.path.expanduser("~"), cargo_home()]
    marks = [f"{folder.rstrip('/')}/" for folder in folders if folder.rstrip("/")]
    # The folder of the sources can be as short as /src, which is in the paths of
    # crates too. So look for what is in it.
    marks += [f"{ROOT}/src/", f"{ROOT}/admin/", f"{ROOT}/target/", "/Users/", "/home/"]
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


def notices(rust_copyright):
    """The licences, as files of an archive."""
    copyright = rust_copyright or Path(sysroot(), "share/doc/rust/COPYRIGHT-library.html")
    of_rust = read(copyright)
    if RUST_HEADING not in of_rust:
        fail(f"{copyright} isn't the COPYRIGHT-library.html of Rust")
    files = [("COPYRIGHT-library.html", of_rust, 0o644)]
    return files + [(name, read(ROOT / name), 0o644) for name in NOTICES]


def archive(out, system, files, rust_copyright, program="alola"):
    """One .tar.gz or .zip with one folder in it. `files` are name, bytes and mode."""
    files = [*files, *notices(rust_copyright)]
    name = archive_name(system, program)
    pack_all = packed_zip if name.endswith(".zip") else packed_tar
    packed = pack_all(folder_name(system, program), sorted(files), time_of_sources())
    out.mkdir(parents=True, exist_ok=True)
    (out / name).write_bytes(packed)
    print(out / name)


def pack(target, program, out, rust_copyright):
    files = [(program_name(target), check_program(program, target), 0o755),
             ("README.md", read(ROOT / "scripts" / "release-readme.md"), 0o644)]
    archive(out, SYSTEMS[target][0], files, rust_copyright)


def shapes_of_boat():
    """The colour and the corners of each shape in the picture, on 32 by 32."""
    shapes = []
    for colour, path in re.findall(r'<path fill="#(\w{6})" d="([^"]+)"/>', read(ROOT / BOAT).decode()):
        x = y = 0
        for step, numbers in re.findall(r"([A-Za-z])([^A-Za-z]*)", path):
            values = [float(number) for number in re.findall(r"-?[\d.]+", numbers)]
            if step in "zZ":
                continue
            if step == "M":
                (x, y), corners = values, []
                shapes.append((bytes.fromhex(colour), corners))
            elif step in "lL":
                x, y = (x + values[0], y + values[1]) if step == "l" else values
            elif step in "hH":
                x = x + values[0] if step == "h" else values[0]
            elif step in "vV":
                y = y + values[0] if step == "v" else values[0]
            else:
                fail(f"{BOAT} has the step {step}, which this script doesn't know")
            corners.append((x, y))
    if len(shapes) != 4:
        fail(f"{BOAT} isn't the square with a boat of three shapes")
    return shapes


def covered(corners, size):
    """How much of each pixel a shape covers, a row at a time, from 0 to 1."""
    fine = 4
    for row in range(size):
        # Where the amount changes from one pixel to the next.
        changes = [0.0] * (size + 2)
        for part in range(fine):
            y = row + (part + 0.5) / fine
            cuts = sorted(x0 + (y - y0) * (x1 - x0) / (y1 - y0)
                          for (x0, y0), (x1, y1) in zip(corners, corners[1:] + corners[:1])
                          if (y0 <= y) != (y1 <= y))
            for at, sign in zip(cuts, [1, -1] * len(cuts)):
                at = min(max(at, 0.0), float(size))
                whole = int(at)
                changes[whole] += sign * (1 - (at - whole)) / fine
                changes[whole + 1] += sign * (at - whole) / fine
        amount, amounts = 0.0, []
        for change in changes[:size]:
            amount += change
            amounts.append(min(max(amount, 0.0), 1.0))
        yield amounts


def rounded(low, high, radius):
    """A square with round corners."""
    steps = 16
    corners = []
    for turn, (x, y) in enumerate([(high, high), (low, high), (low, low), (high, low)]):
        x += radius if x == low else -radius
        y += radius if y == low else -radius
        for step in range(steps + 1):
            angle = (turn + step / steps) * math.pi / 2
            corners.append((x + radius * math.cos(angle), y + radius * math.sin(angle)))
    return corners


def png(size, margin=0.0):
    """The boat on a square with round corners, and empty space around it."""
    (ground, _), *others = shapes_of_boat()
    low, high = size * margin, size * (1 - margin)
    scale = (high - low) / 32
    shapes = [(colour, [(low + x * scale, low + y * scale) for x, y in corners]) for colour, corners in others]
    rows = zip(covered(rounded(low, high, (high - low) * 0.225), size),
               *(covered(corners, size) for _, corners in shapes))
    lines = bytearray()
    for alphas, *all_amounts in rows:
        lines.append(0)
        for alpha, *amounts in zip(alphas, *all_amounts):
            colour = ground
            for (over, _), amount in zip(shapes, amounts):
                if amount:
                    colour = [a + (b - a) * amount for a, b in zip(colour, over)]
            lines += bytes([*(round(part) for part in colour), round(alpha * 255)])

    def part(kind, content):
        return struct.pack(">I", len(content)) + kind + content + struct.pack(">I", zlib.crc32(kind + content))

    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)) + \
        part(b"IDAT", zlib.compress(bytes(lines), 9)) + part(b"IEND", b"")


def icns():
    """The icon as macOS wants it, in sizes from 32 to 512, with the space that Apple's have."""
    pictures = {size: png(size, 100 / 1024) for size in [32, 64, 128, 256, 512]}
    kinds = [(b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256), (b"ic14", 512),
             (b"ic09", 512)]
    parts = b"".join(kind + struct.pack(">I", len(pictures[size]) + 8) + pictures[size] for kind, size in kinds)
    return b"icns" + struct.pack(">I", len(parts) + 8) + parts


def signed(folder):
    """Signs the app for a Mac without a name ("ad hoc"). Apple's chip starts nothing without
    that. And macOS calls a download "damaged" if only the programs in it are signed, as the
    linker does, and not the app with all that is in it."""
    inside = folder / "Contents" / "MacOS" / APP
    try:
        for path in [inside, folder]:
            subprocess.run(["codesign", "--force", "--sign", "-", "--identifier",
                            APP_ID if path == folder else f"{APP_ID}.program", str(path)], check=True)
        subprocess.run(["codesign", "--verify", "--strict", "--deep", str(folder)], check=True)
    except (OSError, subprocess.CalledProcessError) as error:
        fail(f"can't sign the app, which needs a Mac: {error}")


def mac_app(target, program, licences):
    """The files of the app for a Mac, below the folder `Alola Admin.app`."""
    why = "To show and change the site that you open there."
    about = {
        "CFBundleDevelopmentRegion": "en-GB",
        "CFBundleDisplayName": APP_NAME,
        "CFBundleExecutable": APP_NAME,
        "CFBundleIconFile": "icon",
        "CFBundleIdentifier": APP_ID,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": APP_NAME,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version(),
        "CFBundleVersion": version(),
        "LSApplicationCategoryType": "public.app-category.productivity",
        "LSMinimumSystemVersion": OLDEST_MACOS,
        "NSHighResolutionCapable": True,
        # What macOS says when it asks whether the app may look into these folders.
        **{f"NS{place}UsageDescription": why for place in
           ["DesktopFolder", "DocumentsFolder", "DownloadsFolder", "NetworkVolumes", "RemovableVolumes"]},
    }
    starter = Path(program).with_name(APP_NAME)
    files = [
        ("Contents/Info.plist", plistlib.dumps(about), 0o644),
        (f"Contents/MacOS/{APP}", check_program(program, target), 0o755),
        (f"Contents/MacOS/{APP_NAME}", check_program(starter, target), 0o755),
        ("Contents/Resources/icon.icns", icns(), 0o644),
        # People move the app out of the folder with the licences.
        *((f"Contents/Resources/{name}", content, mode) for name, content, mode in licences),
    ]
    with tempfile.TemporaryDirectory() as folder:
        app = Path(folder).resolve() / f"{APP_NAME}.app"
        for name, content, mode in files:
            path = app / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
            path.chmod(mode)
        signed(app)
        return [(f"{app.name}/{name}", content, 0o755 if name.startswith("Contents/MacOS/") else 0o644)
                for name, content in files_of(app).items()]


def desktop_file():
    """For the list of programs of a Linux desktop. The window of the terminal is what ends the
    app, and `~` is there as such a file can't name the folder of a person in another way."""
    return f"""[Desktop Entry]
Type=Application
Name={APP_NAME}
Comment=Write on your own computer and publish the finished site
Exec=sh -c "exec ~/.local/bin/{APP}"
Icon={APP}
Terminal=true
Categories=Office;Publishing;
""".encode()


def pack_app(target, program, out, rust_copyright):
    system, kind, _ = SYSTEMS[target]
    files = [("README.md", read(ROOT / "scripts" / "release-readme-admin.md"), 0o644)]
    if kind == "macos":
        files += mac_app(target, program, notices(rust_copyright))
    else:
        files.append((program_name(target, APP), check_program(program, target), 0o755))
    if kind == "linux":
        files += [(f"{APP}.desktop", desktop_file(), 0o644), (f"{APP}.png", png(256), 0o644)]
    archive(out, system, files, rust_copyright, APP)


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
    systems = [system for system, _, _ in SYSTEMS.values()]
    wanted = sorted([*map(archive_name, [*systems, WEB]), *(archive_name(system, APP) for system in systems)])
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
    building = commands.add_parser("build")
    building.add_argument("--target", required=True, choices=SYSTEMS)
    checking = commands.add_parser("check")
    checking.add_argument("program")
    packing = commands.add_parser("pack")
    for command in [building, checking, packing]:
        command.add_argument("--app", action="store_true", help=f"{APP} instead of alola")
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
        build(given.target, APP if given.app else "alola")
    elif given.command == "check":
        (check_app if given.app else check)(given.program)
    elif given.command == "pack":
        (pack_app if given.app else pack)(given.target, given.program, given.out, given.rust_copyright)
    elif given.command == "web":
        web(given.dist, given.out, given.rust_copyright)
    else:
        sums(given.dir)


if __name__ == "__main__":
    main()
