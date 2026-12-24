#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.txt, which goes with every copy of Alola.

    python3 scripts/third_party_licenses.py           writes the file
    python3 scripts/third_party_licenses.py --check   fails if it is out of date

It needs Python 3.9, cargo and the rustc of the version in RUST below, and no
network: the crates have to be in cargo's registry, where `cargo fetch --locked`
puts them. The same input gives the same bytes. Anything it doesn't know is an
error, so that no licence is left out.
"""

import html
import json
import os
import re
import subprocess
import sys
import textwrap
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "THIRD-PARTY-LICENSES.txt"
WEB = ROOT / "web" / "vendor" / "LICENSES.txt"

# What people get. The list is the same for both, so it can name a crate that only
# one of them has.
PROGRAMS = ["alola", "alola-admin"]

# What programs are made for, with the options of cargo for each.
TARGETS = {
    "x86_64-unknown-linux-gnu": [],
    "x86_64-unknown-linux-musl": [],
    "aarch64-unknown-linux-gnu": [],
    "aarch64-unknown-linux-musl": [],
    "x86_64-apple-darwin": [],
    "aarch64-apple-darwin": [],
    "x86_64-pc-windows-msvc": [],
    "aarch64-pc-windows-msvc": [],
    "wasm32-wasip1": ["--no-default-features"],
}

# Code that was ported or closely followed. The second is found in the name of a
# file in a folder of this repository, which has the licence.
FOLLOWED = [
    ("Pico 2.1.4", "pico", "how a site is read, and what themes get"),
    ("PicoDeprecated", "pico-deprecated", "themes for older versions of Pico"),
    ("Parsedown and Parsedown Extra", "parsedown", "Markdown, as a port"),
    ("libxml2 2.9.10", "libxml2", "how its HTML parser mends HTML inside of Markdown"),
    ("Symfony YAML 2.8", "symfony-yaml", "YAML, as a port"),
    ("timelib 2018", "timelib", "reading dates, as a port"),
    ("Twig 1.44.8", "twig", "its operators, the rules of its lexer, and escaping"),
    ("PHP 7.4", "php", "the rules of strip_tags"),
]

# The Rust that the programs are built with, in .github/workflows. The notices of
# its library are taken from the COPYRIGHT-library.html that comes with it, and
# from the files in licences/rust/. With another version, look at all below anew.
RUST = "1.89.0"

# The crates of the Rust library that are in the programs, as its std/Cargo.toml
# and library/Cargo.lock have them for Linux, macOS, Windows and WebAssembly.
# Their notices are in COPYRIGHT-library.html.
CRATES_WITH_NOTICES = {"cfg-if", "gimli", "hashbrown", "libc", "rustc-demangle", "wasi"}
# The file leaves out these. licences/rust/NAME.txt is their LICENSE-MIT (of
# miniz_oxide: LICENSE) from https://static.crates.io, with the SHA-256 that
# library/Cargo.lock names. std_detect is at crates/std_detect of
# https://github.com/rust-lang/stdarch at 8099c08d, as Rust 1.89.0 has it.
CRATES_WITHOUT_NOTICES = {
    "addr2line": ("0.25.0", "The gimli Developers"),
    "adler2": ("2.0.1", "Jonas Schievink, oyvindln"),
    "memchr": ("2.7.5", "Andrew Gallant"),
    "miniz_oxide": ("0.8.9", "Frommi, oyvindln, Rich Geldreich"),
    "object": ("0.37.1", "The gimli Developers"),
    "std_detect": ("0.1.5", "The Rust Project Developers"),
}
# Its crates that are for tests, for building, or for systems that the programs
# aren't for.
CRATES_NOT_IN_PROGRAMS = {
    "cc", "dlmalloc", "fortanix-sgx-abi", "getopts", "hermit-abi", "r-efi", "r-efi-alloc",
    "rand", "rand_core", "rand_xorshift", "rustc-literal-escaper", "shlex", "unicode-width",
    "unwinding", "windows-sys", "windows-targets", "windows_aarch64_gnullvm",
    "windows_aarch64_msvc", "windows_i686_gnu", "windows_i686_gnullvm", "windows_i686_msvc",
    "windows_x86_64_gnu", "windows_x86_64_gnullvm", "windows_x86_64_msvc",
}
# The libraries that come with rustc, all of which are looked at above.
TOOLCHAIN_LIBRARIES = {
    "addr2line", "adler2", "alloc", "cfg_if", "compiler_builtins", "core", "getopts", "gimli",
    "hashbrown", "libc", "memchr", "miniz_oxide", "object", "panic_abort", "panic_unwind",
    "proc_macro", "profiler_builtins", "rustc_demangle", "rustc_literal_escaper",
    "rustc_std_workspace_alloc", "rustc_std_workspace_core", "rustc_std_workspace_std", "std",
    "std_detect", "sysroot", "test", "unicode_width", "unwind", "wasi",
}
# Parts of the library's own tree that COPYRIGHT-library.html names, and the one
# that is only in programs for Fuchsia.
IN_TREE = {".", "library/backtrace", "library/core/src/unicode/unicode_data.rs",
           "library/std/src/sync/mpmc"}
IN_TREE_ELSEWHERE = {"library/std/src/sys/sync/mutex/fuchsia.rs"}

# The C libraries that Rust links into programs, at the versions that Rust 1.89
# ships. Cargo knows nothing of them, nor do the notices that come with Rust. Each
# file in licences/ is word for word from the project, at the place named. See
# src/ci/ of Rust 1.89.0 for the versions: musl 1.2.3 (scripts/musl-toolchain.sh)
# and the wasi-libc of wasi-sdk 25 (host-x86_64/dist-various-2/Dockerfile).
# libunwind is that of src/llvm-project, LLVM 20.1.7.
MUSL = "git://git.musl-libc.org/musl, tag v1.2.3 (7a43f6fe)"
WASI_LIBC = "https://github.com/WebAssembly/wasi-libc at 574b88da (wasi-sdk-25)"
C_LIBRARIES = [
    ("musl 1.2.3, in the programs for Linux that are static; wasi-libc has parts of it too,\n"
     "with the same notice", "musl", f"COPYRIGHT of {MUSL}"),
    ("wasi-libc, in the program for WebAssembly; used under the MIT licence",
     "wasi-libc", f"LICENSE of {WASI_LIBC}"),
    ("The MIT licence of wasi-libc", "wasi-libc-mit", f"LICENSE-MIT of {WASI_LIBC}"),
    ("cloudlibc, a part of wasi-libc", "cloudlibc",
     f"libc-bottom-half/cloudlibc/LICENSE of {WASI_LIBC}"),
    ("dlmalloc, a part of wasi-libc", "dlmalloc",
     f"the start of dlmalloc/src/malloc.c of {WASI_LIBC}"),
    ("LLVM libunwind 20.1.7, in the programs for Linux that are static", "libunwind",
     "libunwind/LICENSE.TXT of https://github.com/rust-lang/llvm-project at 9b1bf4cf"),
]

# Where a crate leaves the choice, the first of these is taken.
PREFERRED = [
    "MIT",
    "ISC",
    "Zlib",
    "BSD-3-Clause",
    "Unicode-3.0",
    "CC0-1.0",
    "Unlicense",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "0BSD",
]

# How the text of a licence is told, tried in this order.
KNOWN_TEXTS = [
    ("PHP-3.01", ["The PHP License, version 3.01"]),
    ("Apache-2.0 WITH LLVM-exception", ["TERMS AND CONDITIONS FOR USE", "LLVM Exceptions"]),
    ("Apache-2.0", ["TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"]),
    ("CC0-1.0", ["CC0 1.0 Universal"]),
    ("Unlicense", ["This is free and unencumbered software"]),
    ("Unicode-3.0", ["UNICODE LICENSE V3"]),
    ("BSD-3-Clause", ["Redistributions in binary form", "Neither the name"]),
    ("Zlib", ["This software is provided 'as-is', without any express"]),
    ("ISC", ["for any purpose with or without fee is hereby granted"]),
    ("MIT", ["Permission is hereby granted, free of charge"]),
]

# Files that only say which licences there are.
POINTERS = [
    "This project is dual-licensed under the Unlicense and MIT licenses.",
    "Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or",
    "MIT OR Apache-2.0",
]

LICENSE_FILE = re.compile(r"licen[cs]e|copying|copyright|notice|third.?party", re.I)
SOURCE_FILE = re.compile(r"\.(rs|toml|json|py|sh|c|h|html)$", re.I)
COPYRIGHT = re.compile(r"\s*Copyright\s+(\(c\)|©|\d{4})", re.I)
TITLE = re.compile(r"\s*\(?(the )?(mit|isc|zlib|bsd 3-clause) license( \(mit\))?\)?\s*", re.I)

INTRO = """\
Alola has the MIT licence, which is in the file LICENSE. It also has code by
others in it, or follows theirs closely. This file has their notices, and goes
with every copy of the program, next to LICENSE.

It is made by scripts/third_party_licenses.py. Don't change it by hand.

It covers the program for Linux, macOS, Windows and WebAssembly, so not all of it
is in every copy. Crates that only make code while the program is built are in it
too. Each licence is here once, after the list of what it is for. Where a crate
leaves the choice between licences, one is named here. If a crate's own files
name no holder of the copyright, the authors in its Cargo.toml are given.

This product includes PHP software, freely available from
<http://www.php.net/software/>

The program also has parts of the Rust standard library in it, which is by the
Rust Project Developers (see https://thanks.rust-lang.org) and has the MIT licence
or the Apache License 2.0. Its notices and those of its crates are below, as "in
the Rust library", with its further notices and those of the C libraries that
Rust links in at the end. They are those of Rust 1.89.0.
"""


def fail(message):
    sys.exit(f"third_party_licenses.py: {message}")


def read(path):
    text = path.read_text(encoding="utf-8-sig")
    lines = [line.rstrip() for line in text.splitlines()]
    return "\n".join(lines).strip("\n")


def words(text):
    return " ".join(text.split())


def kind_of(text):
    """The name of a licence, or None for a text that isn't known."""
    flat = words(text)
    for name, marks in KNOWN_TEXTS:
        if all(mark in flat for mark in marks):
            return name
    return None


def crates():
    """The packages that go into the programs: normal dependencies of alola and its app."""
    found = {}
    for target, options in TARGETS.items():
        command = ["cargo", "metadata", "--offline", "--locked", "--format-version", "1"]
        command += ["--filter-platform", target, *options]
        run = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        if run.returncode != 0:
            fail(
                f"cargo metadata failed for {target}. `cargo fetch --locked` gets what is "
                f"missing.\n{run.stderr.decode('utf-8', 'replace')}"
            )
        data = json.loads(run.stdout)
        packages = {package["id"]: package for package in data["packages"]}
        nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
        own = [i for i in data["workspace_members"] if packages[i]["name"] in PROGRAMS]
        if len(own) != len(PROGRAMS):
            fail(f"the workspace lacks one of {', '.join(PROGRAMS)}")
        waiting, seen = list(own), set(own)
        while waiting:
            for dep in nodes[waiting.pop()]["deps"]:
                normal = any(kind["kind"] is None for kind in dep["dep_kinds"])
                if normal and dep["pkg"] not in seen:
                    seen.add(dep["pkg"])
                    waiting.append(dep["pkg"])
        for package in seen - set(own):
            found[package] = packages[package]
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def chosen(expression, crate):
    """Which licences to follow, from an SPDX expression such as
    `(MIT OR Apache-2.0) AND Unicode-3.0`."""
    # `/` is the old way to write OR.
    tokens = re.findall(r"[()]|[^\s()]+", (expression or "").replace("/", " OR "))

    def either():
        options = [both()]
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            options.append(both())
        return min(options, key=lambda names: max(PREFERRED.index(name) for name in names))

    def both():
        names = one()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            names = names + one()
        return names

    def one():
        token = tokens.pop(0)
        if token == "(":
            names = either()
            if tokens.pop(0) != ")":
                raise ValueError
            return names
        if tokens and tokens[0] == "WITH":
            tokens.pop(0)
            token = f"{token} WITH {tokens.pop(0)}"
        PREFERRED.index(token)
        return [token]

    try:
        names = either()
        if tokens:
            raise ValueError
    except (IndexError, ValueError):
        fail(f"{crate} has the licence {expression!r}, which this script doesn't know")
    return names


def license_files(folder):
    """The licence files of a crate, those of code it has copied in too."""
    for path, folders, files in os.walk(folder):
        folders[:] = sorted(name for name in folders if name not in {"target", ".git"})
        for name in sorted(files):
            looks = LICENSE_FILE.search(name) or name.upper() == "UNLICENSE"
            if looks and not SOURCE_FILE.search(name):
                yield Path(path, name)


class Texts:
    """Licence texts, each once, with what they are for."""

    def __init__(self):
        self.groups = {}

    def add(self, kind, text, who, notes):
        lines = text.split("\n")
        holders = [line.strip() for line in lines if COPYRIGHT.match(line)]
        body = [line for line in lines if not COPYRIGHT.match(line) and not TITLE.fullmatch(line)]
        # The appendix of Apache's licence is no part of its terms.
        terms = "\n".join(body).split("END OF TERMS AND CONDITIONS")[0]
        # Only the words count, not how the lines are broken.
        key = (kind, re.sub(r"[\W_]+", "", terms).lower())
        # The first copy is the one that is shown.
        # Those with several notices, or one in a heading, stay as they are.
        whole = kind in {"Other", "PHP-3.01"}
        shown = textwrap.dedent(text if whole else "\n".join(body)).strip("\n")
        group = self.groups.setdefault(key, {"text": shown, "users": []})
        group["users"].append((who, holders + notes(holders)))

    def add_standard(self, kind, who, notes):
        """For a crate without a licence file: the text that most others have."""
        fitting = [group for (name, _), group in self.groups.items() if name == kind]
        if not fitting:
            fail(f"{who} has no licence file, and no other crate has the text of {kind}")
        max(fitting, key=lambda group: len(group["users"]))["users"].append((who, notes))

    def written(self):
        order = [*PREFERRED, "PHP-3.01", "Other"]
        groups = sorted(
            self.groups.items(),
            key=lambda item: (order.index(item[0][0]), -len(item[1]["users"]), item[0][1]),
        )
        shown = set()
        for (kind, _), group in groups:
            title = "Notice of a crate" if kind == "Other" else f"Licence: {kind}"
            if kind in shown:
                title += ", in other words"
            shown.add(kind)
            lines = [heading(title), "For:", ""]
            for who, notes in group["users"]:
                lines.append(f"- {who}")
                lines += [f"    {note}" for note in dict.fromkeys(notes)]
            lines += ["", "-" * 80, "", group["text"], ""]
            yield "\n".join(lines)


def heading(title):
    return f"{'=' * 80}\n{title}\n{'=' * 80}\n"


def authors(package):
    names = [re.sub(r"\s*<[^>]*>", "", author) for author in package["authors"]]
    if names:
        return f"Authors: {', '.join(names)}"
    return f"No authors named. See {package['repository'] or package['name']}"


def holders_or(named):
    """The notes for a crate: who wrote it, if its licence file doesn't say."""

    def notes(holders):
        # Some name only a year.
        if any(re.search(r"[^\W\d_]", re.sub(r"(?i)copyright|\(c\)", "", h)) for h in holders):
            return []
        return [named]

    return notes


def add_crate(texts, package):
    who = f"{package['name']} {package['version']}"
    folder = Path(package["manifest_path"]).parent
    wanted = chosen(package["license"], who)
    named = re.findall(r"[^\s()/]+(?: WITH \S+)?", package["license"])
    missing = list(wanted)

    notes = holders_or(authors(package))
    for path in license_files(folder):
        text = read(path)
        where = path.relative_to(folder)
        kind = kind_of(text)
        # Code of others in the crate, whatever its licence.
        foreign = len(where.parts) > 1 or re.search(r"third.?party", path.name, re.I)
        if foreign:
            mixed = "third" in path.name.lower()
            # Such a file can hold several licences, so it stays in one piece.
            label = f"{who}, for code by others in it ({where.as_posix()})"
            texts.add("Other" if mixed or not kind else kind, text, label, lambda holders: [])
        elif kind in wanted:
            texts.add(kind, text, who, notes)
            if kind in missing:
                missing.remove(kind)
        elif kind is None and not any(words(text).startswith(p) for p in POINTERS):
            fail(f"{who} has {where}, which this script doesn't know")
        elif kind is not None and kind not in named:
            texts.add(kind, text, who, notes)
    return [(kind, who, package) for kind in missing]


def followed_file(key):
    """The licence of a program that Alola follows, wherever it is now."""
    name = re.compile(rf"(licen[cs]e[-_.])?{re.escape(key)}\.(txt|md)", re.I)
    found = []
    for path, folders, files in os.walk(ROOT):
        skipped = {"target", ".git", "tests", "node_modules"}
        folders[:] = [f for f in folders if f not in skipped and not f.endswith(".nosync")]
        for file in files:
            full = Path(path, file)
            if name.fullmatch(file) and re.search("licen[cs]e", str(full.relative_to(ROOT)), re.I):
                found.append(full)
    if len(found) != 1:
        fail(f"there should be one licence file for {key}, not {len(found)}")
    return found[0]


def rustc(*options):
    run = subprocess.run(["rustc", *options], cwd=ROOT, stdout=subprocess.PIPE, text=True)
    return run.stdout.strip() if run.returncode == 0 else fail("rustc failed")


def rust_notices():
    """COPYRIGHT-library.html, once it is sure that it is the one of RUST and
    that all it names is known. Returns the blocks of its crates and its tree."""
    anew = "See RUST in this script: the notices of the Rust library have to be looked at anew."
    for path in sorted((ROOT / ".github" / "workflows").glob("*.yml")):
        for version in re.findall(r"rustup toolchain install (\S+)", read(path)):
            if version != RUST:
                fail(f"{path.name} takes Rust {version}, and the notices are those of {RUST}. {anew}")
    said = rustc("--version")
    if not said.startswith(f"rustc {RUST} "):
        fail(f"this needs rustc {RUST}, not {said!r}. `rustup default {RUST}` takes it. {anew}")
    libraries = Path(rustc("--print", "target-libdir")).glob("*.rlib")
    new = {path.stem[3:].rsplit("-", 1)[0] for path in libraries} - TOOLCHAIN_LIBRARIES
    if new:
        fail(f"rustc has libraries that aren't known: {', '.join(sorted(new))}. {anew}")

    text = read(Path(rustc("--print", "sysroot"), "share/doc/rust/COPYRIGHT-library.html"))
    tree, _, others = text.partition('id="out-of-tree-dependencies"')
    crates = {}
    for block in others.split("<h3>\N{PACKAGE} ")[1:]:
        found = re.match(r"(.+?)-(\d[^<]*)</h3>", block)
        name = found[1] if found else block[:40]
        if name not in CRATES_WITH_NOTICES | CRATES_NOT_IN_PROGRAMS:
            fail(f"the Rust library has a crate that isn't known: {name}. {anew}")
        if name in CRATES_WITH_NOTICES:
            crates[name] = (found[2], block)
    parts = {}
    for block in tree.split("<b>File/Directory:</b> <code>")[1:]:
        name = block.partition("</code>")[0]
        if name not in IN_TREE | IN_TREE_ELSEWHERE:
            fail(f"the Rust library has a part that isn't known: {name}. {anew}")
        if name in IN_TREE:
            parts[name] = block
    missing = sorted((CRATES_WITH_NOTICES - set(crates)) | (IN_TREE - set(parts)))
    if missing:
        fail(f"COPYRIGHT-library.html doesn't name {', '.join(missing)}. {anew}")
    return crates, parts


def add_rust_library(texts, crates, parts):
    def file(name):
        return read(ROOT / "licences" / "rust" / f"{name}.txt")

    def field(block, name):
        return [html.unescape(value).strip() for value in re.findall(f"<b>{name}:</b> ([^<]*)", block)]

    mit = file("rust")
    for folder, block in sorted(parts.items()):
        licence = field(block, "License")[0]
        named = [f"Copyright: {holder}" for holder in field(block, "Copyright")]
        kind, text = {"Apache-2.0 OR MIT": ("MIT", mit),
                      "Unicode-3.0": ("Unicode-3.0", file("unicode"))}.get(licence) or fail(
            f"the Rust library's {folder} has the licence {licence!r}, which this script doesn't know")
        texts.add(kind, text, f"The Rust library: {folder}", lambda holders, named=named: named)

    # COPYRIGHT-library.html doesn't name this one. The lines are those at the
    # start of the file in Rust 1.89.0, whose code is in every program.
    credit = ["Original implementation taken from rust-memchr.",
              "Copyright 2015 Andrew Gallant, bluss and Nicolas Koch"]
    texts.add("MIT", mit, "The Rust library: library/core/src/slice/memchr.rs",
              lambda holders: credit)

    for name, (version, block) in sorted(crates.items()):
        who = f"{name} {version}"
        files = [html.unescape(body).strip("\n") for body in
                 re.findall(r"<pre>(.*?)</pre>", block, re.S)]
        files = ["\n".join(line.rstrip() for line in body.split("\n")) for body in files]
        authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in field(block, "Authors"))
        for kind in chosen(field(block, "License")[0], who):
            text = next((body for body in files if kind_of(body) == kind), None)
            if text is None:
                fail(f"COPYRIGHT-library.html has no text of {kind} for {who}")
            texts.add(kind, text, f"{who}, in the Rust library", holders_or(f"Authors: {authors}"))

    for name, (version, authors) in sorted(CRATES_WITHOUT_NOTICES.items()):
        texts.add("MIT", file(name), f"{name} {version}, in the Rust library",
                  holders_or(f"Authors: {authors}"))
    texts.add("MIT", mit, "compiler_builtins 0.1.160, in the Rust library",
              lambda holders: ['It has more notices at the end, under "compiler_builtins".'])


def further_rust_notices():
    """Whole, as the files they are from have them."""
    yield heading("compiler_builtins, in the Rust library")
    yield read(ROOT / "licences" / "rust" / "compiler-builtins.txt") + "\n"


def c_libraries():
    """Their notices, whole, as they are more than one licence each."""
    yield heading("C libraries")
    for what, key, source in C_LIBRARIES:
        text = read(ROOT / "licences" / f"LICENSE-{key}.txt")
        yield "\n".join(["-" * 80, what, f"From: {source}", "-" * 80, "", text, ""])


def made():
    rust_crates, rust_parts = rust_notices()
    texts = Texts()
    for name, key, what in FOLLOWED:
        path = followed_file(key)
        text = read(path)
        kind = kind_of(text) or fail(f"{path} has a licence that this script doesn't know")
        texts.add(kind, text, f"{name}: {what}", lambda holders: [])
    without = []
    for package in crates():
        without += add_crate(texts, package)
    for kind, who, package in without:
        note = "It has no licence file, so this is the standard text of the licence it names."
        texts.add_standard(kind, who, [note, authors(package)])
        print(f"no licence file: {who} ({kind})", file=sys.stderr)
    add_rust_library(texts, rust_crates, rust_parts)
    parts = [INTRO, *texts.written(), *further_rust_notices(), *c_libraries()]
    if WEB.exists():
        parts.append(f"{heading('The web page')}\n{read(WEB)}\n")
    return "\n".join(parts).encode("utf-8")


def main():
    options = sys.argv[1:]
    if options not in ([], ["--check"]):
        fail("the only option is --check")
    new = made()
    if not options:
        OUTPUT.write_bytes(new)
    elif not OUTPUT.exists() or OUTPUT.read_bytes() != new:
        fail(f"{OUTPUT.name} is out of date. Run python3 scripts/third_party_licenses.py")


if __name__ == "__main__":
    main()
