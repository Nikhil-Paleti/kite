#!/usr/bin/env bash
# Runs kite end to end in Docker: a release build of kite, its fetch
# service in a container of its own (kite fetches only through it), Caddy with the
# Caddyfile from deploy/, a stand-in
# for tessera's forward auth, and stand-ins for the sites kite reads (an
# RSS feed, Hacker News, Hugging Face papers, YouTube and an
# OpenAI-compatible API). scripts/e2e/drive.py then uses kite as its owner
# and as a scheduled agent over MCP would: adds interests, sources and
# watch terms, scores over MCP and through the API, and makes ideas.
#
#   scripts/e2e.sh
#
# Any arguments go to `docker run` for the builds (a proxy), as with
# check.sh. Everything runs in one network namespace, so the Caddyfile's
# 127.0.0.1 addresses work unchanged; nothing is published on the host.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
mkdir -p "$work/bin"
names=(kite-e2e-stub kite-e2e-fetch kite-e2e-kite kite-e2e-caddy)
cleanup() {
    docker rm -f "${names[@]}" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

echo "== build kite"
docker run --rm -v "$root/web":/web -w /web -v kite-check-node-modules:/web/node_modules "$@" \
    node:24 sh -euc 'npm ci --no-audit --no-fund --loglevel=error && npm run build >/dev/null'
docker run --rm -v "$root":/src -w /src -v kite-cargo-registry:/usr/local/cargo/registry \
    -v kite-e2e-target:/src/target -v "$work/bin":/out "$@" \
    rust:1-alpine sh -euc 'cargo build --release --locked && cp target/release/kite /out/kite'

echo "== start"
mkdir -p "$work/kite" "$work/fetch"
openssl rand -hex 32 >"$work/kite-secret"
chmod 600 "$work"/*-secret
{
    printf '{\n\tadmin off\n}\n'
    sed 's#^kite.example.com {#http://kite.localhost {#' "$root/deploy/Caddyfile"
} >"$work/Caddyfile"

docker run -d --name kite-e2e-stub \
    --add-host kite.localhost:127.0.0.1 \
    -v "$root/scripts/e2e":/e2e:ro node:24 python3 -u /e2e/stub.py >/dev/null
ns=(--network container:kite-e2e-stub)
docker run -d --name kite-e2e-fetch "${ns[@]}" -v "$work/fetch":/run/kite-fetch \
    -v "$work/bin":/bin-in:ro \
    debian:bookworm /bin-in/kite fetch --socket /run/kite-fetch/fetch.sock >/dev/null
docker run -d --name kite-e2e-kite "${ns[@]}" \
    -v "$work/kite":/data -v "$work/kite-secret":/run/proxy-secret:ro \
    -v "$work/bin":/bin-in:ro -v "$work/fetch":/run/kite-fetch \
    -e KITE_FETCHER=/run/kite-fetch/fetch.sock \
    -e KITE_ADDR=127.0.0.1:8002 -e KITE_DB=/data/kite.db \
    -e KITE_PROXY_SECRET_FILE=/run/proxy-secret -e KITE_OWNER=me \
    -e KITE_USER_HEADER=X-Tessera-User -e KITE_AGENT_HEADER=X-Tessera-Token \
    -e KITE_SCOPE_HEADER=X-Tessera-Scope \
    debian:bookworm /bin-in/kite >/dev/null
docker run -d --name kite-e2e-caddy "${ns[@]}" -v "$work/Caddyfile":/etc/caddy/Caddyfile:ro \
    -e KITE_PROXY_SECRET="$(cat "$work/kite-secret")" caddy:2 >/dev/null
sleep 3

echo "== drive"
if ! docker run --rm "${ns[@]}" -v "$root/scripts/e2e":/e2e:ro node:24 python3 -u /e2e/drive.py; then
    echo "== kite's log"
    docker logs kite-e2e-kite 2>&1 | tail -30
    echo "== the fetch service's log"
    docker logs kite-e2e-fetch 2>&1 | tail -15
    exit 1
fi

# kite's refusal of the inside feed came from the fetch service.
if docker logs kite-e2e-fetch 2>&1 | grep -q 'not fetched'; then
    echo "ok   kite fetched through its fetch service"
else
    echo "FAIL kite fetched through its fetch service: its log shows no fetches"
    exit 1
fi
