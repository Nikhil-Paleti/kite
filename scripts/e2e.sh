#!/usr/bin/env bash
# Runs kite end to end in Docker: a release build of kite and of slate,
# Caddy with the Caddyfiles from deploy/ (kite's and slate's), a stand-in
# for tessera's forward auth, and stand-ins for the sites kite reads (an
# RSS feed, Hacker News, Hugging Face papers, YouTube and an
# OpenAI-compatible API). scripts/e2e/drive.py then uses kite as its owner
# and as a scheduled agent over MCP would: syncs interests from slate, adds
# sources and watch terms, scores over MCP and through the API, makes ideas
# and sends one to slate as a task.
#
#   SLATE_DIR=../slate scripts/e2e.sh      # a slate checkout to build
#
# Any arguments go to `docker run` for the builds (a proxy), as with
# check.sh. Everything runs in one network namespace, so the Caddyfiles'
# 127.0.0.1 addresses work unchanged; nothing is published on the host.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
slate="$(cd "${SLATE_DIR:?set SLATE_DIR to a slate checkout}" && pwd)"
work="$(mktemp -d)"
mkdir -p "$work/bin"
names=(kite-e2e-stub kite-e2e-slate kite-e2e-kite kite-e2e-caddy)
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

echo "== build slate"
docker run --rm -v "$slate/web":/web -w /web -v kite-e2e-slate-node-modules:/web/node_modules "$@" \
    node:24 sh -euc 'npm ci --no-audit --no-fund --loglevel=error && npm run build >/dev/null'
docker run --rm -v "$slate":/src -w /src -v kite-cargo-registry:/usr/local/cargo/registry \
    -v kite-e2e-slate-target:/src/target -v "$work/bin":/out "$@" \
    rust:1-alpine sh -euc 'cargo build --release --locked && cp target/release/slate /out/slate'

echo "== start"
mkdir -p "$work/kite" "$work/slate"
openssl rand -hex 32 >"$work/kite-secret"
openssl rand -hex 32 >"$work/slate-secret"
chmod 600 "$work"/*-secret
{
    printf '{\n\tadmin off\n}\n'
    sed 's#^slate.example.com {#http://slate.localhost {#' "$slate/deploy/Caddyfile"
    # kite's block, without the (tessera) snippet slate's file defines too.
    awk '/^\(tessera\) \{/{skip=1} skip&&/^}/{skip=0;next} !skip' "$root/deploy/Caddyfile" |
        sed 's#^kite.example.com {#http://kite.localhost {#'
} >"$work/Caddyfile"

docker run -d --name kite-e2e-stub \
    --add-host slate.localhost:127.0.0.1 --add-host kite.localhost:127.0.0.1 \
    -v "$root/scripts/e2e":/e2e:ro node:24 python3 -u /e2e/stub.py >/dev/null
ns=(--network container:kite-e2e-stub)
for app in slate kite; do
    port=$([ "$app" = slate ] && echo 8001 || echo 8002)
    up=$(echo "$app" | tr a-z A-Z)
    docker run -d --name "kite-e2e-$app" "${ns[@]}" \
        -v "$work/$app":/data -v "$work/$app-secret":/run/proxy-secret:ro \
        -v "$work/bin":/bin-in:ro \
        -e "${up}_ADDR=127.0.0.1:$port" -e "${up}_DB=/data/$app.db" \
        -e "${up}_PROXY_SECRET_FILE=/run/proxy-secret" -e "${up}_OWNER=me" \
        -e "${up}_USER_HEADER=X-Tessera-User" -e "${up}_AGENT_HEADER=X-Tessera-Token" \
        -e "${up}_SCOPE_HEADER=X-Tessera-Scope" \
        debian:bookworm "/bin-in/$app" >/dev/null
done
docker run -d --name kite-e2e-caddy "${ns[@]}" -v "$work/Caddyfile":/etc/caddy/Caddyfile:ro \
    -e KITE_PROXY_SECRET="$(cat "$work/kite-secret")" \
    -e SLATE_PROXY_SECRET="$(cat "$work/slate-secret")" caddy:2 >/dev/null
sleep 3

echo "== drive"
if ! docker run --rm "${ns[@]}" -v "$root/scripts/e2e":/e2e:ro node:24 python3 -u /e2e/drive.py; then
    echo "== kite's log"
    docker logs kite-e2e-kite 2>&1 | tail -30
    exit 1
fi
