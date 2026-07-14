# Stage 1: Build
FROM rust:1-slim-bookworm AS builder

WORKDIR /usr/src/stellerpad-rpc
COPY . .

# Install build dependencies (pkg-config, libssl-dev for HTTPS requests)
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

RUN cargo build --release

# Stage 2: Runtime
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /usr/src/stellerpad-rpc/target/release/stellerpad-rpc /app/stellerpad-rpc
COPY --from=builder /usr/src/stellerpad-rpc/config.toml /app/config.toml

EXPOSE 8080

ENTRYPOINT ["/app/stellerpad-rpc", "/app/config.toml"]
