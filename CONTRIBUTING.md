# Contributing

Bug reports, themes that don't work, and changes are welcome. A bug report helps most with a small page or template, what
Pico makes of it, and what Alola does.

[docs/design.md](docs/design.md) says how Alola works. The rule is: the same page as Pico, or a loud error with file and
line. For anything big, please open an issue first.

## Before you send a change

These are the checks of [CI](.github/workflows/ci.yml), which uses Rust 1.89.0:

    cargo fmt --all --check
    cargo fetch --locked
    python3 scripts/third_party_licenses.py --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    ALOLA_OPTIMISED=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true \
        cargo test --locked --release --workspace

`--release` matters, as some tests measure time. `--workspace` takes in `admin/`, the app, and `xtask/`, the tools for working on Alola. Without
it, cargo only looks at the command `alola`. The tests need neither PHP nor Docker.

The same program runs in the [web page](web/README.md), so CI checks that too. This needs Node 22 or later, Chrome, and
`rustup target add wasm32-wasip1`:

    web/build-engine.sh
    cargo build --locked --release
    node web/test/compare.mjs
    node --test web/test/*.test.mjs
    node web/build.mjs
    node web/test/browser.mjs --profile /tmp/alola-chrome --shots /tmp/alola-shots
    node web/test/ways-out.mjs --browser chrome --profile /tmp/alola-chrome-2

CI tests the same files only once: after a branch has passed, `main` and a tag with the same files don't run the tests again.

CI runs the tests of Alola and of the app on Windows too, but not those of `xtask/`. What is different there is in `tests/windows.rs`.
Some tests need links or rights that only Linux and macOS have, so they don't run there. What Alola makes of the names
of Windows is in `src/windows.rs`. Its tests run on every system. To see whether a change compiles for Windows, from any
system:

    rustup target add x86_64-pc-windows-msvc
    cargo clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings

CI also tries what makes the [releases](#make-a-release):

    python3 scripts/test_release.py
    python3 scripts/test_notices.py
    python3 scripts/test_already_tested.py
    python3 scripts/release.py check target/release/alola
    python3 scripts/release.py check --app target/release/alola-admin

The [app](docs/guide.md#writing-with-the-app) is in `admin/`, and its page in `admin/ui/`. The page is plain JavaScript and CSS, which
the program has in itself, so there is nothing to build but the program:

    cargo build --locked --release --workspace
    cargo test --locked --release -p alola-admin
    node admin/ui-test/run.mjs
    node admin/ui-test/real.mjs target/release/alola target/release/alola-admin

Both tests with `node` need Chrome, with its path in `CHROME` if they don't find it. CI runs both, in Chrome on Linux. `run.mjs`
tries the page with answers that are made up, and a part of a name after it runs only those tests. `real.mjs` goes the main way with the real
programs, from a new blog to publishing. With `SHOTS=FOLDER` in front, both take pictures. `update.mjs`, by hand, tries a whole update
with archives of two versions, of which the older can be one that is out.
`takeover.mjs`, also by hand, starts a newer version while an older one runs.

To try the app without touching your own list of sites, give it another folder for its files:

    ALOLA_ADMIN_STATE=/tmp/alola-admin target/release/alola-admin --no-browser

If the app looks different after your change, take the pictures of it anew. `live.mjs` takes the one of `alola serve`, and
`videos.mjs` makes the two videos, for which it also needs `img2webp` of libwebp:

    node docs/pictures/app.mjs target/release/alola-admin
    node docs/pictures/live.mjs target/release/alola
    node docs/pictures/videos.mjs target/release/alola-admin

The folders for `--profile` must be new, never your own profile. On Linux, say where Chrome is: `--chrome FILE` for
`browser.mjs`, and `--program FILE` for `ways-out.mjs`. If you change the page, run `ways-out.mjs` with
`--browser firefox` too, and both in WebKit, the engine of Safari, as CI doesn't. The [README](web/README.md#work-on-it) of
the page says how.

## Expected answers come from real Pico, not from memory

If a change is about what Pico does, add a case for it, and let real Pico give the answer. It runs in a container.
[corpus/README.md](corpus/README.md) says how to start it, how to add cases, and how to compare whole themes:

    cargo xtask corpus

`cargo xtask --help` lists the other tools.

## Add a theme to `alola theme`

1. Add its line to `corpus/themes.txt`. One that is made for Alola, works with any blog and
   wants no settings goes into `corpus/more-themes.txt`.
2. Give it a place in `docs/themes.md`, with a picture, its author and its licence, in the same form as the others.
3. Run `cargo xtask theme-list`. It fetches the theme and writes `src/themes/list.txt`. Look at what has changed there: these files
   go onto other people's computers.

## Make a release

This is for the owner. [The release workflow](.github/workflows/release.yml) builds the programs for Linux, macOS and
Windows, the app `alola-admin` too, and the web page, tries them, and packs them with their licences and a file of checksums. It never publishes
anything. It makes no draft of files that haven't passed CI.

Before the repository is public, add a tag ruleset for `v*` in its settings, so that only the owner can set or move such
a tag.

1. Set the new version in `Cargo.toml` and `admin/Cargo.toml`, run `cargo build` so that `Cargo.lock` has it too, and get both into `main`. See
   that CI passes there.
2. Try it by hand if you like: on GitHub, under Actions, start "Release" on `main`. It only builds. The archives are with
   the run, under `release`, for five days.
3. Tag that commit of `main` with the same version, with a `v` before it, and push the tag:

       git tag v1.2.3
       git push origin v1.2.3

   If the tag and `Cargo.toml` differ, the run stops.
4. The run makes a draft release. Look at its notes and files, and try a program. Let the last version that is out update itself to the new one,
   on a Mac and on Linux, with the archives of the app from both releases:

       node admin/ui-test/update.mjs target/release/alola alola-admin-1.2.2-macos-arm64.zip alola-admin-1.2.3-macos-arm64.zip

   Then publish it by hand.
5. `README.md`, `docs/guide.md` and `docs/first-blog.md` have the version in their links and commands, and
   `docs/github-pages.yml` has it too. Change it there together with `Cargo.toml`; a test compares them. The links work once the release is published.

The README in the archives is `scripts/release-readme.md`, `scripts/release-readme-admin.md` for the
app, and `scripts/release-readme-web.md` for the web page.

If the run fails after the draft was made, delete the draft before you run it again. The macOS programs aren't signed with
an Apple developer's certificate, nor notarised. The Windows programs aren't signed either. Their archives are `.zip` files.

To make an archive on your own computer, for the system it has (here a Mac with Apple's chip):

    program=$(python3 scripts/release.py build --target aarch64-apple-darwin)
    python3 scripts/release.py check "$program"
    python3 scripts/release.py pack --target aarch64-apple-darwin --program "$program" --out target/dist

With `--app` after each `build`, `check` and `pack`, it is the app. It has archives of its own, `alola-admin-VERSION-SYSTEM`, as
`alola update` and links go by the names of the others. For a Mac, the script makes `Alola Admin.app`, which needs a Mac with
Apple's command line tools (`xcode-select --install`). The boat on it is drawn from `starter/assets/icon.svg`, and what a double click
starts is `admin/mac/start.m`. The script seals the app without a name ("ad hoc"), as macOS calls a download "damaged" without that.

### What a release has to keep

The app that people have updates itself, and only the old version decides how. If one of these changes, it can't get the new one any more:

- the names `alola-admin-VERSION-SYSTEM.zip` (`.tar.gz` for Linux) and `SHA256SUMS`, and the tag `vVERSION`
- in the archive, one folder with the archive's name, and in it `Alola Admin.app`, `alola-admin` or `alola-admin.exe`
- for a Mac, the identifier `io.github.danielpullan.alola-admin`, a seal that `codesign --verify --strict --deep` accepts, and the program at
  `Contents/MacOS/alola-admin`
- `--version`, which prints `alola-admin VERSION` and nothing else, and `--no-browser`
- `ALOLA_ADMIN_STATE` and the usual folder for the app's files, and in it `taking-over.json` with `time`, `host`, `secret` and `sites`
- `/proof` at the same address with the same secret, within 60 seconds. The new version answers it before it opens a site, as macOS may ask the person
  about the folder first
- `alola-admin` and `alola-admin-site`, the names under which the page keeps the secret and the site, and `/api/start`, which the old page asks until
  the new version answers
- on a Mac, the app runs as long as its program does, as `open -W` waits for it. On Linux, the new program stays in the foreground, as the old one
  waits for it. On Windows, it removes `alola-admin.before-update.exe`

New versions can read more than that, but not less.

## Licences

Alola has the [MIT licence](LICENSE), and so will your change. If you add or update a crate, or port code from another
program, make the list of notices anew:

    python3 scripts/third_party_licenses.py

The list also has the notices of the Rust library, so the script needs the Rust that CI uses. For another version of
Rust, set `RUST` in the script and go through what follows it, as `--check` will tell you.

For ported code, add the program to `FOLLOWED` in that script, and its licence to `licences/`.
