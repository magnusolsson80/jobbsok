#!/usr/bin/env bash
# Builds the release binary without local folder names inside it. Rust puts source paths (your home folder, the cargo cache,
# the project folder) into panic messages; they are remapped here so a binary built on your machine does not carry them.
# Usage: packaging/build-release.sh [extra cargo build arguments, e.g. --target aarch64-apple-darwin]
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
sysroot="$(rustc --print sysroot)"
# the general remapping comes first and the specific ones last: a later --remap-path-prefix wins over an earlier one
flags="--remap-path-prefix=$HOME=/home/user --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$sysroot=/rust --remap-path-prefix=$root=/src"
export RUSTFLAGS="${RUSTFLAGS:-} $flags"
exec cargo build --release -p jobbsok "$@"
