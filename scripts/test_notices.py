#!/usr/bin/env python3
"""That THIRD-PARTY-LICENSES.txt has the notices of the C libraries that Rust
links into the programs, word for word. It needs no build and no network.

    python3 scripts/test_notices.py
"""

import hashlib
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
}


def lines(path):
    return "\n".join(line.rstrip() for line in path.read_text(encoding="utf-8").splitlines()).strip("\n")


class Notices(unittest.TestCase):
    def test_the_c_libraries_have_their_notices(self):
        notices = (ROOT / "THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
        for name, digest in UPSTREAM.items():
            with self.subTest(name):
                file = ROOT / "licences" / name
                self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(), digest)
                self.assertIn(lines(file), notices)


if __name__ == "__main__":
    unittest.main()
