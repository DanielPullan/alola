#!/usr/bin/env python3
"""That THIRD-PARTY-LICENSES.txt has the notices of the C libraries that Rust
links into the programs, word for word. It needs no build and no network.

    python3 scripts/test_notices.py
"""

import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# The SHA-256 of each file as its own project has it, at the version that
# Rust 1.89 ships. scripts/third_party_licenses.py names the sources.
UPSTREAM = {
    "LICENSE-musl.txt":
        "f9bc4423732350eb0b3f7ed7e91d530298476f8fec0c6c427a1c04ade22655af",
    "LICENSE-wasi-libc.txt":
        "2711a8b5a5cdfef0e639f96c1aca12ae23d7d64a02d0507f1bdf14d2b27bbc3a",
    "LICENSE-wasi-libc-mit.txt":
        "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3",
    "LICENSE-cloudlibc.txt":
        "c8b789cf5a746611e6300a0cc7750dbf92b61912a709d04e639245f7290656d0",
    "LICENSE-dlmalloc.txt":
        "80cd40e7a6955355308ece79af9e8dcb3646af20e79c75ac6f3f9bf02536e929",
    "LICENSE-libunwind.txt":
        "b5efebcaca80879234098e52d1725e6d9eb8fb96a19fce625d39184b705f7b6d",
    "rust/addr2line.txt":
        "e99d88d232bf57d70f0fb87f6b496d44b6653f99f8a63d250a54c61ea4bcde40",
    "rust/adler2.txt":
        "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3",
    "rust/compiler-builtins.txt":
        "2969a0bcd77a330cbc608ddbfaa8c650bf8138fdb21322f7cb3ae1fa5bc45da0",
    "rust/memchr.txt":
        "0f96a83840e146e43c0ec96a22ec1f392e0680e6c1226e6f3ba87e0740af850f",
    "rust/miniz_oxide.txt":
        "4108245a1f2df9d4e94df8abed5b4ba0759bb2f9b40a6b939f1be141077ae50b",
    "rust/object.txt":
        "0b74dfa0bcee5c420c6b7f67b4b2658f9ab8388c97b8e733975f2cecbdd668a6",
    "rust/rust.txt":
        "b71bd43a069ca0641a9ecfe585ca7b3c53b5cc1608f8b68321168698e28b5ea1",
    "rust/std_detect.txt":
        "29662666b44dff84977b46e05642cdef910bc3a93a17b5fd86e632bafa59cf21",
    "rust/unicode.txt":
        "f5062c9a188d81dfe66b56db4182dcf9e4b17c0d9b0d311a8e20b3a1b075c443",
}

# What of the Rust library is in the programs, at Rust 1.89.0.
IN_THE_PROGRAMS = [
    "addr2line 0.25.0", "adler2 2.0.1", "cfg-if 1.0.1", "compiler_builtins 0.1.160", "gimli 0.32.0",
    "hashbrown 0.15.4", "libc 0.2.174", "memchr 2.7.5", "miniz_oxide 0.8.9", "object 0.37.1",
    "rustc-demangle 0.1.25", "std_detect 0.1.5", "wasi 0.11.1+wasi-snapshot-preview1",
]


def lines(path):
    return "\n".join(line.rstrip() for line in path.read_text(encoding="utf-8").splitlines()).strip("\n")


class Notices(unittest.TestCase):
    def test_the_c_libraries_have_their_notices(self):
        notices = (ROOT / "THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
        for name, digest in UPSTREAM.items():
            with self.subTest(name):
                file = ROOT / "licences" / name
                self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(), digest)
                text = lines(file)
                if name.startswith("rust/") and name != "rust/compiler-builtins.txt":
                    for holder in re.findall(r"^\s*(Copyright (?:\(c\)|©|\d{4}).*?)\s*$", text, re.M):
                        self.assertIn(holder, notices)
                else:
                    self.assertIn(text, notices)

    def test_each_part_of_the_rust_library_is_named(self):
        notices = (ROOT / "THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
        for part in IN_THE_PROGRAMS:
            self.assertIn(f"\n- {part}, in the Rust library\n", notices)
        for folder in [".", "library/backtrace", "library/core/src/unicode/unicode_data.rs",
                       "library/std/src/sync/mpmc"]:
            self.assertIn(f"\n- The Rust library: {folder}\n", notices)
        self.assertNotIn("come with the Rust compiler", notices)

    def test_the_code_taken_from_rust_memchr_keeps_its_credit(self):
        notices = (ROOT / "THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
        self.assertIn(
            "\n- The Rust library: library/core/src/slice/memchr.rs\n"
            "    Copyright (c) The Rust Project Contributors\n"
            "    Original implementation taken from rust-memchr.\n"
            "    Copyright 2015 Andrew Gallant, bluss and Nicolas Koch\n", notices)


class Check(unittest.TestCase):
    """--check stops if the Rust of this repository isn't the one the notices are of."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name).resolve()
        shutil.copytree(ROOT / "licences", self.folder / "licences")
        shutil.copytree(ROOT / ".github", self.folder / ".github")
        (self.folder / "scripts").mkdir()
        shutil.copy(ROOT / "scripts" / "third_party_licenses.py", self.folder / "scripts")

    def check(self, said, rustc="1.89.0", crates=(), libraries=()):
        sysroot = self.folder / "sysroot"
        html = sysroot / "share/doc/rust/COPYRIGHT-library.html"
        html.parent.mkdir(parents=True, exist_ok=True)
        html.write_text('<h2 id="out-of-tree-dependencies">x</h2>' + "".join(
            f"<h3>\N{PACKAGE} {crate}</h3>" for crate in crates), encoding="utf-8")
        (sysroot / "lib").mkdir(exist_ok=True)
        for name in libraries:
            (sysroot / "lib" / f"lib{name}-0123456789abcdef.rlib").write_bytes(b"")
        fake = self.folder / "rustc"
        answers = {"--version": f"rustc {rustc} (x)", "sysroot": str(sysroot),
                   "target-libdir": str(sysroot / "lib")}
        fake.write_text(f"#!{sys.executable}\nimport sys\nprint({answers!r}[sys.argv[-1]])\n")
        fake.chmod(0o755)
        run = subprocess.run(
            [sys.executable, "-B", str(self.folder / "scripts/third_party_licenses.py"), "--check"],
            capture_output=True, text=True,
            env=dict(os.environ, PATH=f"{self.folder}{os.pathsep}{os.environ['PATH']}"),
        )
        self.assertNotEqual(run.returncode, 0)
        self.assertNotIn("Traceback", run.stderr)
        self.assertIn(said, run.stderr)

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_a_workflow_that_takes_another_rust(self):
        workflow = self.folder / ".github/workflows/ci.yml"
        workflow.write_text(workflow.read_text().replace("toolchain install 1.89.0", "toolchain install 1.90.0"))
        self.check("1.90.0")

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_another_rustc(self):
        self.check("rustc 1.89.0", rustc="1.90.0")

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_a_crate_that_the_rust_library_did_not_have(self):
        self.check("brand-new", crates=["brand-new-1.0.0"])

    @unittest.skipIf(os.name != "posix", "needs a script that runs")
    def test_a_library_that_the_toolchain_did_not_have(self):
        self.check("brand_new", libraries=["std", "brand_new"])


if __name__ == "__main__":
    unittest.main()
