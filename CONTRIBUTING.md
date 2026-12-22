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

`--release` matters, as some tests measure time. `--workspace` takes in `xtask/`, the tools for working on Alola. Without
it, cargo only looks at Alola itself. The tests need neither PHP nor Docker.

## Expected answers come from real Pico, not from memory

If a change is about what Pico does, add a case for it, and let real Pico give the answer. It runs in a container.
[corpus/README.md](corpus/README.md) says how to start it, how to add cases, and how to compare whole themes:

    cargo xtask corpus

`cargo xtask --help` lists the other tools.

## Licences

Alola has the [MIT licence](LICENSE), and so will your change. If you add or update a crate, or port code from another
program, make the list of notices anew:

    python3 scripts/third_party_licenses.py

For ported code, add the program to `FOLLOWED` in that script, and its licence to `licences/`.
