FROM lukemathwalker/cargo-chef:latest-rust-1.100-slim-bookworm AS chef
WORKDIR /usr/src

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /usr/src/recipe.json ./recipe.json
# Dependencies build in their own layer: cached until Cargo.toml/lock change.
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release --bin oxidized_canvas-cli

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl wget \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /usr/app

COPY --from=builder /usr/src/assets/ /usr/app/assets/
COPY --from=builder /usr/src/config /usr/app/config
COPY --from=builder /usr/src/target/release/oxidized_canvas-cli /usr/app/oxidized_canvas-cli

ENTRYPOINT ["/usr/app/oxidized_canvas-cli"]
CMD ["start"]
