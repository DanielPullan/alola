#!/usr/bin/env python3
"""Tests of scripts/release.py. They need no build and no network.

    python3 scripts/test_release.py
"""

import hashlib
import os
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "release.py"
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


def macho(cpu):
    return struct.pack("<II", 0xFEEDFACF, cpu) + bytes(56)


PROGRAMS = {
    "x86_64-unknown-linux-musl": ("linux-x86_64", elf(62)),
    "aarch64-unknown-linux-musl": ("linux-arm64", elf(183)),
    "aarch64-apple-darwin": ("macos-arm64", macho(0x0100000C)),
    "x86_64-apple-darwin": ("macos-x86_64", macho(0x01000007)),
}


class Release(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.out = self.folder / "out"
        self.copyright = self.folder / "COPYRIGHT-library.html"
        self.copyright.write_text("<p>the Rust library</p>\n")

    def run_it(self, *arguments, fails=None):
        environment = dict(os.environ, SOURCE_DATE_EPOCH="1700000000")
        run = subprocess.run(
            [sys.executable, str(SCRIPT), *map(str, arguments)],
            capture_output=True, text=True, env=environment,
        )
        if fails is None:
            self.assertEqual(run.returncode, 0, run.stderr)
        else:
            self.assertNotEqual(run.returncode, 0, "it should have failed")
            self.assertIn(fails, run.stderr)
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

    def web(self, out=None, **options):
        dist = self.folder / "dist"
        dist.mkdir(exist_ok=True)
        for name in ["index.html", "_headers", "nginx.conf"]:
            (dist / name).write_text(name)
        (dist / "alola.wasm").write_text("not for the archive")
        self.run_it(
            "web", "--dist", dist, "--rust-copyright", self.copyright,
            "--out", out or self.out, **options,
        )

    def test_the_tag_has_to_be_the_version(self):
        self.assertEqual(self.run_it("version"), f"{VERSION}\n")
        self.run_it("version", "--tag", f"v{VERSION}")
        for tag in [VERSION, f"v{VERSION}-rc1", "v9.9.9", ""]:
            self.run_it("version", "--tag", tag, fails="Cargo.toml")

    def test_an_archive_has_the_program_and_its_notices(self):
        for target, (system, content) in PROGRAMS.items():
            self.pack(target, content)
            name = f"alola-{VERSION}-{system}"
            with tarfile.open(self.out / f"{name}.tar.gz") as archive:
                modes = {member.name: member.mode for member in archive.getmembers()}
                self.assertEqual(archive.extractfile(f"{name}/alola").read(), content)
                readme = archive.extractfile(f"{name}/README.md").read()
                self.assertEqual(readme, (ROOT / "README.md").read_bytes())
            self.assertEqual(modes, {
                f"{name}/COPYRIGHT-library.html": 0o644,
                f"{name}/LICENSE": 0o644,
                f"{name}/README.md": 0o644,
                f"{name}/THIRD-PARTY-LICENSES.txt": 0o644,
                f"{name}/alola": 0o755,
            })

    def test_the_web_page_has_its_settings_files(self):
        self.web()
        name = f"alola-{VERSION}-web-page"
        with tarfile.open(self.out / f"{name}.tar.gz") as archive:
            names = sorted(archive.getnames())
        files = ["COPYRIGHT-library.html", "LICENSE", "README.md", "THIRD-PARTY-LICENSES.txt",
                 "_headers", "index.html", "nginx.conf"]
        self.assertEqual(names, [f"{name}/{file}" for file in files])

    def test_the_same_input_gives_the_same_bytes(self):
        content = PROGRAMS["aarch64-apple-darwin"][1]
        archive = f"alola-{VERSION}-macos-arm64.tar.gz"
        self.pack("aarch64-apple-darwin", content)
        first = (self.out / archive).read_bytes()
        os.utime(self.copyright, (1, 1))
        self.pack("aarch64-apple-darwin", content, out=self.folder / "again")
        self.assertEqual((self.folder / "again" / archive).read_bytes(), first)

    def test_a_program_for_another_system_is_refused(self):
        self.pack("aarch64-unknown-linux-musl", elf(62), fails="not made for")
        self.pack("x86_64-apple-darwin", macho(0x0100000C), fails="not made for")
        self.pack("x86_64-unknown-linux-musl", macho(0x01000007), fails="not made for")
        self.pack("x86_64-unknown-linux-musl", elf(62, interpreter=True), fails="not static")
        self.assertFalse(self.out.exists())

    def test_a_path_of_this_computer_is_refused(self):
        for path in [str(ROOT), os.path.expanduser("~"), "/Users/someone", "/home/someone"]:
            content = elf(62) + f"{path}/src/main.rs".encode()
            self.pack("x86_64-unknown-linux-musl", content, fails="path")
        self.assertFalse(self.out.exists())

    def test_no_archive_without_the_notices_of_rust(self):
        self.copyright.unlink()
        self.pack("x86_64-unknown-linux-musl", elf(62), fails="COPYRIGHT-library.html")
        self.assertFalse(self.out.exists())

    def test_one_file_of_checksums_over_all_archives(self):
        for target, (_, content) in PROGRAMS.items():
            self.pack(target, content)
        self.run_it("sums", "--dir", self.out, fails="web-page")
        self.web()
        self.run_it("sums", "--dir", self.out)
        lines = (self.out / "SHA256SUMS").read_text().splitlines()
        archives = sorted(path.name for path in self.out.glob("*.tar.gz"))
        self.assertEqual(len(archives), 5)
        self.assertEqual(lines, [
            f"{hashlib.sha256((self.out / name).read_bytes()).hexdigest()}  {name}"
            for name in archives
        ])
        (self.out / "more.tar.gz").write_bytes(b"x")
        self.run_it("sums", "--dir", self.out, fails="more.tar.gz")

    @unittest.skipIf(os.name != "posix", "needs a shell")
    def test_a_program_that_does_nothing_fails_the_check(self):
        program = self.program(f"#!/bin/sh\necho alola {VERSION}\n".encode())
        program.chmod(0o755)
        self.run_it("check", program, fails="build")
        program.write_text("#!/bin/sh\necho alola 0.0.0\n")
        self.run_it("check", program, fails="--version")


if __name__ == "__main__":
    unittest.main()
