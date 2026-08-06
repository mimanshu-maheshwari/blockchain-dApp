# syntax=docker/dockerfile:1
#
# Built from the repository root so the Cargo workspace manifest and the shared
# lockfile are inside the build context:
#   docker build -f collector/Dockerfile .
# The generated observer Compose file already uses that context.

FROM rust:1.96.0-bookworm AS builder
WORKDIR /build

# Workspace members must all be present for Cargo to resolve the workspace,
# even though only the collector is compiled. .dockerignore keeps the context
# to sources.
COPY Cargo.toml Cargo.lock ./
COPY tools ./tools
COPY visualizer ./visualizer
COPY collector ./collector
RUN cargo build --locked --release --package besu-observation-collector

FROM debian:bookworm-slim AS runtime
RUN useradd --create-home --uid 10001 --shell /usr/sbin/nologin collector

COPY --from=builder /build/target/release/besu-observation-collector /usr/local/bin/besu-observation-collector

USER collector
EXPOSE 9080
ENV COLLECTOR_LISTEN_ADDR=0.0.0.0:9080
ENTRYPOINT ["/usr/local/bin/besu-observation-collector"]
