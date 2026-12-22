# Alola

Rust rewrite of Pico CMS, compatible with existing Pico 2.x sites.

- Design: `docs/superpowers/specs/2026-12-15-engine-design.md`
- Plans: `docs/superpowers/plans/2026-12-15-core-engine.md` (stage 1), `docs/superpowers/plans/2026-12-22-older-themes-markdown-twig.md` (stage 2, current)
- Execution: subagent-driven (superpowers:subagent-driven-development)

## Stages

| # | Name | Plan |
|---|---|---|
| 1 | Tango | Core engine |
| 2 | DrPepper | Markdown Extra + translator gaps + themes for older versions of Pico |
| 3 | Ribena | Static build (a Pico site as plain HTML, CSS and JS), the other commands, releases |
| 4 | Guinness | Built-in plugin replacements |
| 5 | Vimto | Multi-site mode |

## Tools

- `cargo xtask` has the tools in `xtask/`. `cargo xtask corpus` compares Alola's pages with real Pico's: see `corpus/README.md`.
- `cargo test --release --workspace` and `cargo clippy --workspace --all-targets` take in both crates. Without `--workspace` they leave out `xtask`.
- `cargo build --release` builds Alola alone, so nothing that `xtask` needs has a part in it.

## Versioning

`<StageName>.<stage>.<task>.<revisions>` — e.g. `DrPepper.2.5.2` = stage 2, task 5, revised twice.
- Used for git tags and releases. No spaces in stage names (git refs).
- `Cargo.toml` keeps a semver version (`0.<stage>.<task>`) because Cargo requires it.

## Branches

`<StageName>-<8 random hex chars>`, e.g. `Tango-8fac1db3`. Generate with `openssl rand -hex 4`.

## GitHub

Private repo `alola`.
