# syntax=docker/dockerfile:1

FROM rust:1.96.0-bookworm AS builder
WORKDIR /build

COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --locked --release

FROM debian:bookworm-slim AS runtime
RUN useradd --create-home --uid 10001 --shell /usr/sbin/nologin collector

COPY --from=builder /build/target/release/besu-observation-collector /usr/local/bin/besu-observation-collector

USER collector
EXPOSE 9080
ENV COLLECTOR_LISTEN_ADDR=0.0.0.0:9080
ENTRYPOINT ["/usr/local/bin/besu-observation-collector"]
