# ── Stage 1: chef base ──────────────────────────────────────────────────────
FROM lukemathwalker/cargo-chef:latest-rust-slim-bookworm AS chef
RUN apt-get update && \
    apt-get install -y --no-install-recommends build-essential && \
    rm -rf /var/lib/apt/lists/*

# ── Stage 2: 生成依赖清单 ────────────────────────────────────────────────────
FROM chef AS planner
WORKDIR /build
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# ── Stage 3: 编译依赖（层缓存，代码不变时直接复用）────────────────────────
FROM chef AS builder
WORKDIR /build
COPY --from=planner /build/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json

# 依赖已缓存，只重新编译应用本身
COPY . .
RUN cargo build --release

# ── Stage 4: 最终运行镜像 ────────────────────────────────────────────────────
FROM debian:bookworm-slim

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates && \
    rm -rf /var/lib/apt/lists/* && \
    useradd -m -u 1000 submerge

COPY --from=builder /build/target/release/submerge /usr/local/bin/submerge

USER submerge
WORKDIR /home/submerge

VOLUME ["/home/submerge/.submerge"]
EXPOSE 7878
CMD ["submerge"]
