# syntax=docker/dockerfile:1.7
# Builds every Rust service in one compile, then one small image per service (pick with --target):
#   docker build -f infra/docker/rust.Dockerfile --target identity .
# Used by the local stack (Compose) and by deploy/deploy.sh on the server. Bases pinned by digest;
# Dependabot bumps them.
FROM docker.io/library/rust:1.100-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS build
# protoc for the generated code; libprotobuf-dev holds the well-known types (CLAUDE.md, Issues and fixes)
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler libprotobuf-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY services ./services
COPY clients ./clients
COPY proto ./proto
COPY config ./config
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p identity -p keys -p conversations -p messaging -p edge-agent \
    && mkdir /out && cp target/release/identity target/release/keys target/release/conversations \
       target/release/messaging target/release/edge-agent /out/

FROM docker.io/library/debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS base
# 10001 is shared with the gateway image so both can use the same Unix socket; in production it maps
# to the peerku user (UserNS=keep-id)
RUN useradd --system --uid 10001 --user-group peerku \
    && install -d -o 10001 -g 10001 -m 0770 /run/peerku \
    && apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
USER 10001
ENTRYPOINT ["/usr/local/bin/service"]

FROM base AS identity
COPY --from=build /out/identity /usr/local/bin/service

FROM base AS keys
COPY --from=build /out/keys /usr/local/bin/service

FROM base AS conversations
COPY --from=build /out/conversations /usr/local/bin/service

FROM base AS messaging
COPY --from=build /out/messaging /usr/local/bin/service

FROM base AS edge-agent
COPY --from=build /out/edge-agent /usr/local/bin/service
