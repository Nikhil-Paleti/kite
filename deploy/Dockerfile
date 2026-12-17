# syntax=docker/dockerfile:1
# Builds kite's x86_64 Linux release binary. It is statically linked against
# musl, so it runs on any x86_64 Linux regardless of the host's glibc. Use
# deploy/build.sh, which copies the result to ./kite. The web app is built
# first and embedded in the binary.

FROM node:24 AS web
# mica, the shared UI kit, installs from a GitHub tag, so this image needs
# git (the full node image has it).
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

FROM rust:1-alpine AS server
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY migrations/ migrations/
COPY build.rs ./
COPY --from=web /web/dist web/dist/
RUN test -f web/dist/index.html
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --target x86_64-unknown-linux-musl \
    && cp target/x86_64-unknown-linux-musl/release/kite /kite

# Only the binary, for `docker build --output`.
FROM scratch AS out
COPY --from=server /kite /kite
