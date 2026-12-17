#!/usr/bin/env bash
# The checks every pull request runs, in Docker, so they need nothing on the
# host but Docker: formatting, clippy with warnings as errors, and the tests.
# kite has no hosted CI; paste this script's output into the pull request.
# Any arguments go to `docker run` (a proxy, a network), as with build.sh.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

docker run --rm \
    -v "$root":/src -w /src \
    -v kite-cargo-registry:/usr/local/cargo/registry \
    -v kite-check-target:/src/target \
    "$@" \
    rust:1-alpine sh -euc '
        rustup component add rustfmt clippy >/dev/null 2>&1
        rustc --version
        echo "== cargo fmt --check"; cargo fmt --check
        echo "== cargo clippy"; cargo clippy --locked --all-targets -- -D warnings
        echo "== cargo test"; cargo test --locked
    '
