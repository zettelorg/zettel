# syntax=docker/dockerfile:1
#
# One image, one binary. The server embeds the built SPA with rust-embed, which
# reads web/dist at *Rust compile time*, so the web stage must finish (and be
# copied in) before `cargo build`:
#
#     find (WebAssembly) ──> web (pnpm build) ─────────┐
#                                                      ├──> builder (cargo build --features embed-ui) ──> runtime
#     planner (cargo chef) ────────────────────────────┘
#
#   docker build -t zettel .

# Keep these in lockstep with .mise/config.toml (`cargo xtask ratchet pins`).
# renovate: datasource=docker depName=rust
ARG RUST_VERSION=1.100.1
# renovate: datasource=docker depName=node
ARG NODE_VERSION=24.21.0
# renovate: datasource=npm depName=pnpm
ARG PNPM_VERSION=12.14.0
# renovate: datasource=crate depName=cargo-chef
ARG CARGO_CHEF_VERSION=0.1.78

# --- chef: shared Rust base with cargo-chef installed once.
FROM rust:${RUST_VERSION}-slim-trixie AS chef
ARG CARGO_CHEF_VERSION
WORKDIR /src
# The two optional secrets, here and on the cargo steps below, are a crates.io mirror's configuration
# and token (scripts/ci/cargo-mirror.sh). They exist only while the step runs, never in a layer.
# Without them cargo downloads from crates.io, and Cargo.lock's checksums decide either way.
RUN --mount=type=secret,id=cargo-config,target=/usr/local/cargo/config.toml \
    --mount=type=secret,id=cargo-credentials,target=/usr/local/cargo/credentials.toml \
    cargo install cargo-chef --locked --version "${CARGO_CHEF_VERSION}"

# --- find: the title search for the browser. All of crates/, because `--locked`
# needs every member of the workspace. A change elsewhere in there compiles it
# again to the same bytes, and the stages after this one stay cached.
FROM chef AS find
RUN rustup target add wasm32-unknown-unknown
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY scripts/find ./scripts/find
RUN --mount=type=secret,id=cargo-config,target=/usr/local/cargo/config.toml \
    --mount=type=secret,id=cargo-credentials,target=/usr/local/cargo/credentials.toml \
    bash scripts/find/build.sh

# --- web: build the SPA with the exact pinned pnpm. Installed from the npm
# registry (sha512-verified by npm), not via corepack: Node stopped bundling
# corepack in v25, so this keeps working across the next node bump. Scripts are
# off; pnpm 12 ships as a native binary and needs none.
FROM node:${NODE_VERSION}-trixie-slim AS web
ARG PNPM_VERSION
WORKDIR /web
RUN npm install --global --ignore-scripts --no-fund --no-audit "pnpm@${PNPM_VERSION}"
# Manifests first so `pnpm install` is cached across source-only changes.
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN --mount=type=cache,target=/pnpm-store,sharing=locked \
    pnpm config set store-dir /pnpm-store && \
    pnpm install --frozen-lockfile
COPY web/ ./
COPY --from=find /src/web/src/lib/title-index/wasm ./src/lib/title-index/wasm
RUN pnpm build

# --- planner: reduce the workspace to a dependency-only recipe, which only
# changes when manifests or the lockfile do.
FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo chef prepare --recipe-path recipe.json

# --- builder: compile dependencies (cached layer), then the server itself.
FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
# Same binary and feature selection as the real build below, so everything
# cooked here is reused and nothing extra (e.g. xtask's deps) is compiled.
RUN --mount=type=secret,id=cargo-config,target=/usr/local/cargo/config.toml \
    --mount=type=secret,id=cargo-credentials,target=/usr/local/cargo/credentials.toml \
    cargo chef cook --release --locked -p zettel-server --bin zettel --features embed-ui --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# `sqlx::migrate!` embeds the SQL migrations at compile time too.
COPY migrations ./migrations
# The SPA must be in place before compiling: rust-embed reads it now.
COPY --from=web /web/dist ./web/dist
# What `GET /api/info` answers. Here, so that another version compiles only what is below.
ARG ZETTEL_VERSION=0.0.0-dev
RUN --mount=type=secret,id=cargo-config,target=/usr/local/cargo/config.toml \
    --mount=type=secret,id=cargo-credentials,target=/usr/local/cargo/credentials.toml \
    cargo build --release --locked -p zettel-server --bin zettel --features embed-ui
# The runtime image has no shell that could make a folder.
RUN install --directory --mode 0700 --owner 65532 --group 65532 /cache/zettel

# --- runtime: distroless/cc = glibc + CA certificates, no shell, no package
# manager, runs as uid 65532.
FROM gcr.io/distroless/cc-debian13:nonroot AS runtime
COPY --from=builder /src/target/release/zettel /usr/local/bin/zettel
# For the search indexes, which the server makes from the database. They are the only thing that it writes to a
# disk. A named volume here gets the owner and the rights of this folder.
COPY --from=builder --chown=65532:65532 /cache /var/cache
ENV ZETTEL_CACHE_DIR=/var/cache/zettel
# Listen on all interfaces inside the container (the binary defaults to loopback).
# DATABASE_URL has no default and must be supplied at run time
# (`docker run -e DATABASE_URL=postgres://...`); migrations run on startup.
ENV ZETTEL_BIND=0.0.0.0:8080
# glibc gives large blocks back to the system at once only as long as this does not grow by itself, which it
# does with the first large one. Without it, a few uploads leave the server with memory it does not use.
ENV MALLOC_MMAP_THRESHOLD_=131072
# It also keeps eight heaps for each core, and what is free in one is of no use for the others. A server with many
# cores and little memory would be killed for memory that it does not use.
ENV MALLOC_ARENA_MAX=2
# Numeric so Kubernetes' runAsNonRoot check can verify it without /etc/passwd.
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/zettel"]
