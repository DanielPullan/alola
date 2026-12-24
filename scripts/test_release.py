#!/usr/bin/env python3
"""Tests of scripts/release.py. They need no build and no network.

    python3 scripts/test_release.py
"""

import base64
import hashlib
import json
import os
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = next(
    line.split('"')[1]
    for line in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines()
    if line.startswith("version = ")
)


def elf(machine, interpreter=False):
    """The start of a 64-bit program for Linux, with one entry in its table."""
    header = b"\x7fELF\x02\x01\x01" + bytes(9)
    header += struct.pack("<HHIQQQIHHHHHH", 2, machine, 1, 0, 64, 0, 0, 64, 56, 1, 0, 0, 0)
    return header + struct.pack("<II", 3 if interpreter else 1, 0) + bytes(48)


# The first line of the notices that come with Rust.
RUST_COPYRIGHT = "<h1>Copyright notices for The Rust Standard Library</h1>\n"
TIME = 1700000000


def page(inside=b"nothing"):
    """A page with a program in it, as web/build.mjs puts it there."""
    packer = zlib.compressobj(0, zlib.DEFLATED, -15)
    wasm = b"\0asm" + bytes(200) + inside
    blob = base64.b64encode(packer.compress(wasm) + packer.flush()).decode()
    return f'<script type="text/plain" id="engine">{blob}</script>\n'


def macho(cpu):
    return struct.pack("<II", 0xFEEDFACF, cpu) + bytes(56)


def pe(machine, libraries=("KERNEL32.dll",), later=()):
    """A small program for Windows that asks for these DLLs, some of them later."""
    start, address, raw = 0x40, 0x1000, 0x200
    tables, names = b"", b""
    at = address + 20 * (len(libraries) + 1) + 32 * (len(later) + 1)
    for entry, all_names in [("<IIIII", libraries), ("<IIIIIIII", later)]:
        for name in all_names:
            place = at + len(names)
            fields = (0, 0, 0, place, 0) if entry == "<IIIII" else (1, place, 0, 0, 0, 0, 0, 0)
            tables += struct.pack(entry, *fields)
            names += name.encode() + b"\0"
        tables += bytes(struct.calcsize(entry))
    body = tables + names
    folders = [(0, 0)] * 16
    folders[1] = (address, 20 * (len(libraries) + 1))
    if later:
        folders[13] = (address + folders[1][1], 32 * (len(later) + 1))
    optional = struct.pack("<H", 0x20B) + bytes(110)
    optional += b"".join(struct.pack("<II", *folder) for folder in folders)
    content = b"MZ" + bytes(0x3A) + struct.pack("<I", start) + b"PE\0\0"
    content += struct.pack("<HHIIIHH", machine, 1, 0, 0, 0, len(optional), 0x22) + optional
    content += b".rdata\0\0" + struct.pack("<IIII", len(body), address, len(body), raw) + bytes(16)
    return content + bytes(raw - len(content)) + body


PROGRAMS = {
    "x86_64-unknown-linux-musl": ("linux-x86_64", elf(62)),
    "aarch64-unknown-linux-musl": ("linux-arm64", elf(183)),
    "aarch64-apple-darwin": ("macos-arm64", macho(0x0100000C)),
    "x86_64-pc-windows-msvc": ("windows-x86_64", pe(0x8664)),
    "aarch64-pc-windows-msvc": ("windows-arm64", pe(0xAA64)),
}


class Release(unittest.TestCase):
    """Each test runs a copy of the script in a folder of its own, so that the
    paths of this computer are not the ones it looks for."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name).resolve()
        self.root = self.folder / "sources"
        for name in ["Cargo.toml", "admin/Cargo.toml", "starter/assets/icon.svg", "README.md", "web/README.md", "scripts/release.py",
                     "scripts/release-readme.md", "scripts/release-readme-web.md",
                     "scripts/release-readme-admin.md"]:
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, self.root / name)
        (self.root / "LICENSE").write_text("the licence of Alola\n")
        (self.root / "THIRD-PARTY-LICENSES.txt").write_text("the notices of others\n")
        self.out = self.folder / "out"
        self.copyright = self.folder / "COPYRIGHT-library.html"
        self.copyright.write_text(RUST_COPYRIGHT)
        self.environment = dict(
            os.environ, SOURCE_DATE_EPOCH=str(TIME), HOME=str(self.folder / "home"),
            CARGO_HOME=str(self.folder / "cargo-home"),
        )
        self.environment.pop("CARGO_TARGET_DIR", None)

    def run_it(self, *arguments, fails=None):
        run = subprocess.run(
            [sys.executable, "-B", str(self.root / "scripts" / "release.py"), *map(str, arguments)],
            capture_output=True, text=True, env=self.environment,
        )
        if fails is None:
            self.assertEqual(run.returncode, 0, run.stderr)
        else:
            self.assertNotEqual(run.returncode, 0, "it should have failed")
            self.assertIn(fails, run.stderr)
            self.assertNotIn("Traceback", run.stderr)
        return run.stdout

    def program(self, content, name="alola"):
        path = self.folder / name
        path.write_bytes(content)
        return path

    def pack(self, target, content, out=None, **options):
        return self.run_it(
            "pack", "--target", target, "--program", self.program(content),
            "--rust-copyright", self.copyright, "--out", out or self.out, **options,
        )

    def pack_app(self, target, content, out=None, starter=None, **options):
        """The app, with a `codesign` that only leaves its mark."""
        self.script("codesign", """
import sys
from pathlib import Path
path = Path(sys.argv[-1])
if path.is_dir() and "--sign" in sys.argv:
    (path / "Contents/_CodeSignature").mkdir()
    (path / "Contents/_CodeSignature/CodeResources").write_text("the seal")
""")
        self.environment["PATH"] = f"{self.folder / 'bin'}{os.pathsep}{os.environ['PATH']}"
        if "darwin" in target:
            self.program(starter or content, "Alola Admin")
        return self.run_it(
            "pack", "--app", "--target", target, "--program", self.program(content, "alola-admin"),
            "--rust-copyright", self.copyright, "--out", out or self.out, **options,
        )

    def web(self, out=None, changed=None, **options):
        dist = self.folder / "dist"
        dist.mkdir(exist_ok=True)
        files = {"index.html": page(), "_headers": "the headers\n", "nginx.conf": "for nginx\n",
                 "alola.wasm": "not for the archive", **(changed or {})}
        for name, text in files.items():
            (dist / name).write_text(text)
        self.run_it(
            "web", "--dist", dist, "--rust-copyright", self.copyright,
            "--out", out or self.out, **options,
        )

    def unpacked(self, system, program="alola"):
        """The files of an archive: name without the folder, and content."""
        name = f"{program}-{VERSION}-{system}"
        if (self.out / f"{name}.zip").exists():
            return self.unzipped(name, program)
        with tarfile.open(self.out / f"{name}.tar.gz") as archive:
            self.assertEqual(archive.getnames(), sorted(archive.getnames()))
            for member in archive.getmembers():
                self.assertEqual(
                    (member.mtime, member.uid, member.gid, member.uname, member.gname),
                    (TIME, 0, 0, "", ""), member.name)
                self.assertTrue(member.name.startswith(f"{name}/"), member.name)
                self.assertEqual(member.mode, 0o755 if member.name == f"{name}/{program}" else 0o644)
            return {member.name[len(name) + 1:]: archive.extractfile(member).read()
                    for member in archive.getmembers()}

    def unzipped(self, name, program):
        with zipfile.ZipFile(self.out / f"{name}.zip") as archive:
            self.assertIsNone(archive.testzip())
            self.assertEqual(archive.namelist(), sorted(archive.namelist()))
            for member in archive.infolist():
                self.assertEqual(member.date_time, (2023, 11, 14, 22, 13, 20), member.filename)
                self.assertTrue(member.filename.startswith(f"{name}/"), member.filename)
                is_program = member.filename == f"{name}/{program}.exe" or "/Contents/MacOS/" in member.filename
                mode = 0o755 if is_program else 0o644
                self.assertEqual(member.external_attr >> 16, 0o100000 | mode)
            return {member[len(name) + 1:]: archive.read(member) for member in archive.namelist()}

    def common(self):
        return {
            "COPYRIGHT-library.html": RUST_COPYRIGHT.encode(),
            "LICENSE": b"the licence of Alola\n",
            "THIRD-PARTY-LICENSES.txt": b"the notices of others\n",
        }

    def test_the_tag_has_to_be_the_version(self):
        self.assertEqual(self.run_it("version"), f"{VERSION}\n")
        self.run_it("version", "--tag", f"v{VERSION}")
        for tag in [VERSION, f"v{VERSION}-rc1", "v9.9.9", ""]:
            self.run_it("version", "--tag", tag, fails="Cargo.toml")

    def test_an_archive_has_the_program_and_its_notices(self):
        readme = (ROOT / "scripts" / "release-readme.md").read_bytes()
        for target, (system, content) in PROGRAMS.items():
            self.pack(target, content)
            program = "alola.exe" if "windows" in target else "alola"
            self.assertEqual(
                self.unpacked(system), {**self.common(), "README.md": readme, program: content})

    def test_a_tag_needs_the_same_version_in_the_app(self):
        path = self.root / "admin/Cargo.toml"
        path.write_text(path.read_text().replace(f'version = "{VERSION}"', 'version = "9.9.9"', 1))
        self.run_it("version", "--tag", f"v{VERSION}", fails="admin/Cargo.toml")

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_the_app_has_an_archive_of_its_own(self):
        readme = (ROOT / "scripts" / "release-readme-admin.md").read_bytes()
        for target, (system, content) in PROGRAMS.items():
            self.pack_app(target, content)
            files = self.unpacked(system, "alola-admin")
            self.assertEqual(files.pop("README.md"), readme)
            for name, text in self.common().items():
                self.assertEqual(files.pop(name), text)
            if "windows" in target:
                self.assertEqual(files, {"alola-admin.exe": content})
            elif "linux" in target:
                self.assertEqual(files.pop("alola-admin"), content)
                entry = files.pop("alola-admin.desktop").decode()
                self.assertTrue(entry.startswith("[Desktop Entry]\n"))
                self.assertIn("\nIcon=alola-admin\n", entry)
                self.assertTrue(files.pop("alola-admin.png").startswith(b"\x89PNG"))
                self.assertEqual(files, {})
        # `alola update` looks for an archive of exactly this name.
        self.assertFalse(list(self.out.glob(f"alola-{VERSION}-*")))

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_the_app_for_a_mac(self):
        cpu = 0x0100000C
        self.pack_app("aarch64-apple-darwin", macho(cpu), starter=macho(cpu) + b"starter")
        inside = "Alola Admin.app/Contents/"
        files = {name.removeprefix(inside): content for name, content in
                 self.unpacked("macos-arm64", "alola-admin").items() if name.startswith(inside)}
        about = plistlib.loads(files.pop("Info.plist"))
        self.assertEqual(about["CFBundleShortVersionString"], VERSION)
        self.assertEqual(files[f"MacOS/{about['CFBundleExecutable']}"], macho(cpu) + b"starter")
        self.assertEqual(files["MacOS/alola-admin"], macho(cpu))
        # Without the seal, macOS says that a download is damaged.
        self.assertEqual(files["_CodeSignature/CodeResources"], b"the seal")
        for name, text in self.common().items():
            self.assertEqual(files[f"Resources/{name}"], text)
        icon = files[f"Resources/{about['CFBundleIconFile']}.icns"]
        self.assertEqual((icon[:4], struct.unpack(">I", icon[4:8])[0]), (b"icns", len(icon)))
        at, widths = 8, {}
        while at < len(icon):
            kind, length = struct.unpack_from(">4sI", icon, at)
            widths[kind.decode()] = struct.unpack_from(">II", icon, at + 24)
            at += length
        self.assertEqual(widths, {"ic11": (32, 32), "ic12": (64, 64), "ic07": (128, 128), "ic13": (256, 256),
                                  "ic08": (256, 256), "ic14": (512, 512), "ic09": (512, 512)})
        self.pack_app("aarch64-apple-darwin", macho(cpu), starter=macho(0x01000007), fails="not made for")
        self.pack_app("aarch64-apple-darwin", macho(cpu), starter=macho(cpu) + b"/Users/me/x", fails="path")

    def test_the_app_has_one_name(self):
        name = re.search(r'NAME: &str = "(.+)"', (ROOT / "admin/src/lib.rs").read_text(encoding="utf-8"))[1]
        script = (ROOT / "scripts/release.py").read_text(encoding="utf-8")
        self.assertIn(f'\nAPP_NAME = "{name}"\n', script)
        # The app replaces itself only with one that says it is the same.
        identifier = re.search(r'MAC_ID: &str = "(.+)"', (ROOT / "admin/src/updating.rs").read_text(encoding="utf-8"))[1]
        self.assertIn(f'\nAPP_ID = "{identifier}"\n', script)

    def test_the_web_page_has_its_settings_files(self):
        self.web()
        self.assertEqual(self.unpacked("web-page"), {
            **self.common(),
            "README.md": (ROOT / "scripts" / "release-readme-web.md").read_bytes(),
            "_headers": b"the headers\n",
            "index.html": page().encode(),
            "nginx.conf": b"for nginx\n",
        })

    def test_the_readme_of_an_archive_links_only_to_what_is_in_it(self):
        self.pack("x86_64-unknown-linux-musl", elf(62))
        self.pack("x86_64-pc-windows-msvc", pe(0x8664))
        self.web()
        archives = [("linux-x86_64", "alola"), ("windows-x86_64", "alola"), ("web-page", "alola")]
        if os.name == "posix":
            self.pack_app("x86_64-unknown-linux-musl", elf(62))
            archives.append(("linux-x86_64", "alola-admin"))
        for system, program in archives:
            files = self.unpacked(system, program)
            readme = files["README.md"].decode()
            self.assertNotIn("no release yet", readme)
            targets = re.findall(r"\]\(([^)]*)\)|^\[[^\]]+\]:\s*(\S+)", readme, re.M)
            self.assertTrue(targets, system)
            for target in (a or b for a, b in targets):
                if not target.startswith("https://"):
                    self.assertIn(target, files, system)

    def test_the_same_input_gives_the_same_bytes(self):
        for target, ending in [("aarch64-apple-darwin", "tar.gz"), ("x86_64-pc-windows-msvc", "zip")]:
            system, content = PROGRAMS[target]
            archive = f"alola-{VERSION}-{system}.{ending}"
            self.pack(target, content)
            first = (self.out / archive).read_bytes()
            if ending == "tar.gz":
                # The time of the gzip file itself.
                self.assertEqual(first[4:8], bytes(4))
            os.utime(self.copyright, (1, 1))
            self.environment["TZ"] = "Asia/Tokyo"
            self.pack(target, content, out=self.folder / "again")
            self.assertEqual((self.folder / "again" / archive).read_bytes(), first)

    def test_files_are_dated_by_the_commit_and_never_by_guess(self):
        del self.environment["SOURCE_DATE_EPOCH"]
        self.pack("x86_64-unknown-linux-musl", elf(62), fails="SOURCE_DATE_EPOCH")
        self.assertFalse(self.out.exists())
        self.environment.update(
            GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="a",
            GIT_AUTHOR_EMAIL="a@localhost", GIT_COMMITTER_NAME="a",
            GIT_COMMITTER_EMAIL="a@localhost", GIT_COMMITTER_DATE=f"{TIME} +0000",
        )
        for command in [["init", "-q"], ["commit", "-q", "--allow-empty", "-m", "x"]]:
            subprocess.run(["git", *command], cwd=self.root, env=self.environment, check=True)
        self.pack("x86_64-unknown-linux-musl", elf(62))
        self.unpacked("linux-x86_64")

    def test_a_program_for_another_system_is_refused(self):
        self.pack("aarch64-unknown-linux-musl", elf(62), fails="not made for")
        self.pack("aarch64-apple-darwin", macho(0x01000007), fails="not made for")
        self.pack("x86_64-unknown-linux-musl", macho(0x01000007), fails="not made for")
        self.pack("x86_64-unknown-linux-musl", elf(62, interpreter=True), fails="not static")
        windows = "x86_64-pc-windows-msvc"
        for content in [pe(0xAA64), elf(62), b"MZ", b"MZ" + bytes(100), pe(0x8664)[:0x80], b""]:
            self.pack(windows, content, fails="not made for")
        self.pack("aarch64-pc-windows-msvc", pe(0x8664), fails="not made for")
        for library in ["VCRUNTIME140.dll", "api-ms-win-crt-heap-l1-1-0.dll", "MSVCP140.dll"]:
            self.pack(windows, pe(0x8664, ["KERNEL32.dll", library]), fails="not static")
            self.pack(windows, pe(0x8664, later=[library]), fails="not static")
        self.assertFalse(self.out.exists())

    def paths(self):
        """Paths that must not be in what is packed."""
        return [f"{self.root}/src/main.rs", f"{self.root}/target/x",
                f"{self.environment['HOME']}/x", f"{self.environment['CARGO_HOME']}/x",
                "/Users/someone/x", "/home/someone/x", "C:\\Users\\someone\\x"]

    def test_a_path_of_this_computer_is_refused(self):
        for path in self.paths():
            self.pack("x86_64-unknown-linux-musl", elf(62) + path.encode(), fails="path")
            path = path.replace("/", "\\")
            self.pack("x86_64-pc-windows-msvc", pe(0x8664) + path.encode(), fails="path")
        self.assertFalse(self.out.exists())

    def test_a_web_page_with_a_path_of_this_computer_is_refused(self):
        for path in self.paths():
            for name, text in [("index.html", page(path.encode())), ("index.html", page() + path),
                               ("nginx.conf", path), ("_headers", path)]:
                self.web(changed={name: text}, fails="path")
        # Without the program in it, there is nothing to look at.
        self.web(changed={"index.html": "<p>no program</p>"}, fails="no program")
        self.assertFalse(self.out.exists())

    def test_no_archive_without_the_notices_of_rust(self):
        for text in ["", "<p>something else</p>"]:
            self.copyright.write_text(text)
            self.pack("x86_64-unknown-linux-musl", elf(62), fails="COPYRIGHT-library.html")
        self.copyright.unlink()
        self.pack("x86_64-unknown-linux-musl", elf(62), fails="COPYRIGHT-library.html")
        self.assertFalse(self.out.exists())

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_one_file_of_checksums_over_all_archives(self):
        for target, (_, content) in PROGRAMS.items():
            self.pack(target, content)
        self.web()
        self.run_it("sums", "--dir", self.out, fails="alola-admin")
        for target, (_, content) in PROGRAMS.items():
            self.pack_app(target, content)
        (self.out / f"alola-{VERSION}-web-page.tar.gz").rename(self.folder / "page")
        self.run_it("sums", "--dir", self.out, fails="web-page")
        (self.folder / "page").rename(self.out / f"alola-{VERSION}-web-page.tar.gz")
        self.run_it("sums", "--dir", self.out)
        lines = (self.out / "SHA256SUMS").read_text().splitlines()
        archives = sorted(path.name for path in self.out.iterdir() if path.name != "SHA256SUMS")
        self.assertEqual(len(archives), 11)
        self.assertEqual(sum(name.endswith(".zip") for name in archives), 5)
        self.assertEqual(lines, [
            f"{hashlib.sha256((self.out / name).read_bytes()).hexdigest()}  {name}"
            for name in archives
        ])
        (self.out / "more.tar.gz").write_bytes(b"x")
        self.run_it("sums", "--dir", self.out, fails="more.tar.gz")

    def script(self, name, text):
        path = self.folder / "bin" / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(f"#!{sys.executable}\n{text}")
        path.chmod(0o755)
        return path

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_the_build_takes_out_the_paths_and_strips(self):
        said = self.folder / "said"
        self.script("rustc", f"print({str(self.folder / 'toolchain')!r})\n")
        self.script("cargo", "import json, os, sys\n"
                    f"json.dump([sys.argv[1:], dict(os.environ)], open({str(said)!r}, 'w'))\n")
        self.environment["PATH"] = f"{self.folder / 'bin'}{os.pathsep}{self.environment['PATH']}"
        target = "x86_64-unknown-linux-musl"
        printed = self.run_it("build", "--target", target)
        self.assertEqual(printed, f"{self.root}/target/{target}/release/alola\n")
        arguments, environment = json.loads(said.read_text())
        self.assertEqual(
            arguments, ["build", "--locked", "--release", "--bin", "alola", "--target", target])
        self.assertEqual(environment["CARGO_PROFILE_RELEASE_STRIP"], "true")
        self.assertEqual(environment["CARGO_ENCODED_RUSTFLAGS"].split("\x1f"), [
            f"--remap-path-prefix={path}={name}" for path, name in [
                (self.environment["HOME"], "/builder"), (self.folder / "toolchain", "/rust"),
                (self.environment["CARGO_HOME"], "/cargo"), (self.root, "/alola")]
        ])
        printed = self.run_it("build", "--app", "--target", target)
        self.assertEqual(printed, f"{self.root}/target/{target}/release/alola-admin\n")
        self.assertEqual(json.loads(said.read_text())[0], [
            "build", "--locked", "--release", "-p", "alola-admin", "--bin", "alola-admin", "--target", target])
        target = "aarch64-pc-windows-msvc"
        printed = self.run_it("build", "--target", target)
        self.assertEqual(printed, f"{self.root}/target/{target}/release/alola.exe\n")
        flags = json.loads(said.read_text())[1]["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
        self.assertIn("-Ctarget-feature=+crt-static", flags)

    def stand_in(self, fault):
        """Something that answers as alola does, with one fault."""
        return self.script("alola", f"""
import shutil, sys
from pathlib import Path
fault = {fault!r}
if sys.argv[1] == "--version":
    print("alola {VERSION if fault != "version" else "0.0.0"}")
    sys.exit()
command, root, out = sys.argv[1], Path(sys.argv[3]), Path(sys.argv[5])
if command == "build":
    (out / "about").mkdir(parents=True)
    (out / "index.html").write_text("<strong>bold</strong>")
    (out / "about/index.html").write_text("<title>About | Small site</title>")
    if fault == "rebuild" and root.name == "copy":
        (out / "index.html").write_text("<strong>bold</strong> and more")
else:
    shutil.copytree(root, out)
    if fault != "keeps-pico":
        (out / "index.php").unlink()
    if fault == "loses-page":
        (out / "content/index.md").unlink()
""")

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_the_check_finds_each_fault_of_a_program(self):
        self.run_it("check", self.stand_in(""))
        for fault, said in [("version", "--version"), ("keeps-pico", "`convert`"),
                            ("loses-page", "`convert`"), ("rebuild", "other files")]:
            self.run_it("check", self.stand_in(fault), fails=said)
        self.run_it("check", self.script("alola", f"""
import sys
if sys.argv[1] == "--version":
    print("alola {VERSION}")
"""), fails="`build`")

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_the_check_finds_each_fault_of_the_app(self):
        for fault, said in [("", None), ("version", "--version"), ("silent", "its address"),
                            ("open", "without the secret"), ("preview", "the preview"), ("writes", "changed the site"),
                            ("code", "ended with 3")]:
            self.run_it("check", "--app", self.script("alola-admin", f"""
import json, os, signal, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
fault = {fault!r}
if sys.argv[1] == "--version":
    print("alola-admin {VERSION if fault != "version" else "0.0.0"}")
    sys.exit()
if fault == "silent":
    sys.exit()

class Answer(BaseHTTPRequestHandler):
    def do_GET(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        is_in = self.headers.get("X-Alola-Admin") == "abc" or fault == "open"
        self.send_response(200 if is_in or not self.path.startswith("/api/") else 403)
        self.end_headers()
        if self.path == "/api/start":
            self.wfile.write(json.dumps({{"version": "{VERSION}", "open": {{"id": "1"}}}}).encode())
        elif self.path == "/api/preview":
            if fault == "writes":
                Path(sys.argv[3], "content/index.md").write_text("other")
            self.wfile.write(json.dumps({{"url": address + "/seen"}}).encode())
        elif self.path == "/seen" and fault != "preview":
            self.wfile.write(b"<em>new</em>")
    do_PUT = do_GET

    def log_message(self, *about):
        pass

server = HTTPServer(("127.0.0.1", 0), Answer)
address = f"http://127.0.0.1:{{server.server_port}}"
signal.signal(signal.SIGTERM, lambda *about: os._exit(3 if fault == "code" else 0))
print(f"Its page:\\n    {{address}}/#abc", flush=True)
server.serve_forever()
"""), fails=said)


class Links(unittest.TestCase):
    def test_the_guides_name_the_archives_of_this_version(self):
        version = re.search(r'^version = "(.+)"$', (ROOT / "Cargo.toml").read_text(), re.M)[1]
        systems = {"linux-x86_64.tar.gz", "linux-arm64.tar.gz", "macos-arm64.tar.gz",
                   "windows-x86_64.zip", "windows-arm64.zip"}
        apps = {f"alola-admin-{version}-{system}" for system in [
            "linux-x86_64.tar.gz", "linux-arm64.tar.gz", "macos-arm64.zip",
            "windows-x86_64.zip", "windows-arm64.zip"]}
        named = {}
        for name in ["README.md", "docs/guide.md", "docs/first-blog.md"]:
            text = (ROOT / name).read_text(encoding="utf-8")
            named[name] = set()
            for tag, archive in re.findall(r"/releases/download/v([^/]+)/([\w.-]+)", text):
                self.assertEqual(tag, version, name)
                if archive in apps:
                    continue
                self.assertTrue(archive.startswith(f"alola-{version}-"), archive)
                named[name].add(archive.removeprefix(f"alola-{version}-"))
            for other in re.findall(r"alola-(?:admin-)?(\d[\d.]*\d)-", text) + re.findall(r"(?:^ +|`)alola (\d[\d.]*\d)`?", text, re.M):
                self.assertEqual(other, version, name)
        self.assertEqual(named["README.md"], systems)
        self.assertLessEqual(named["docs/guide.md"], systems)
        self.assertLessEqual(named["docs/first-blog.md"], systems)
        pages = (ROOT / "docs/github-pages.yml").read_text(encoding="utf-8")
        self.assertEqual(re.findall(r"^  ALOLA: (.+)$", pages, re.M), [version])


if __name__ == "__main__":
    unittest.main()
