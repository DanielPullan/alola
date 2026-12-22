#!/bin/sh
# Builds Alola for the browser: web/dist/alola.wasm.
#
# The paths of this computer are taken out of the program, which holds them in
# its messages for panics. This needs `rustup target add wasm32-wasip1`.
set -eu
cd "$(dirname "$0")/.."
here=$(pwd -P)
target=${CARGO_TARGET_DIR:-$here/target}
sysroot=$(rustc --print sysroot)
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# These replace the flags in .cargo/config.toml, so the size of the stack is
# here too. Of two prefixes that match, the last one counts.
space=$(printf '\037')
flags="-Clink-arg=-zstack-size=16777216"
for pair in "$HOME=/home" "$sysroot=/rust" "$cargo_home=/cargo" "$here=/alola"; do
    flags="$flags$space--remap-path-prefix=$pair"
done
CARGO_ENCODED_RUSTFLAGS=$flags cargo build --locked --profile web --bin alola \
    --target wasm32-wasip1 --no-default-features

mkdir -p web/dist
cp "$target/wasm32-wasip1/web/alola.wasm" web/dist/alola.wasm
for path in "$HOME" "$here"; do
    if LC_ALL=C grep -aqF "$path" web/dist/alola.wasm; then
        echo "web/dist/alola.wasm holds the path $path" >&2
        exit 1
    fi
done
ls -l web/dist/alola.wasm
