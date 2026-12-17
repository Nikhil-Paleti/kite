#!/usr/bin/env bash
# Build kite's x86_64 Linux release binary inside Docker and copy it to
# ./kite in the checkout. The host needs only Docker with BuildKit.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

out="$(mktemp -d)"
trap 'rm -rf "$out"' EXIT

DOCKER_BUILDKIT=1 docker build \
    --platform linux/amd64 \
    -f deploy/Dockerfile \
    --target out \
    --output "type=local,dest=$out" \
    "$@" \
    .

install -m 0755 "$out/kite" "$root/kite"
ls -l "$root/kite"
file "$root/kite" 2>/dev/null || true
