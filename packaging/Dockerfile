# syntax=docker/dockerfile:1
# Release builds run on Debian 12 (glibc 2.36) so the AppImage also runs on
# older distributions. Do not switch this to a rolling release base.
FROM debian:12-slim

ARG RUST_VERSION=1.95.0
ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        pkg-config \
        libwayland-dev \
        libxkbcommon-dev \
        grim \
        slurp \
        wl-clipboard \
        coreutils \
        libtesseract5 \
        tesseract-ocr-eng \
        squashfs-tools \
        patchelf \
    && rm -rf /var/lib/apt/lists/*

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain "$RUST_VERSION"

WORKDIR /build/ssu
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src \
    && printf 'fn main() {}\n' > src/main.rs \
    && cargo fetch --locked

COPY src ./src
COPY packaging ./packaging
COPY tests ./tests
RUN mkdir -p /build/hosthome
RUN --mount=type=cache,target=/build/ssu/target,sharing=locked \
    HOME=/build/hosthome packaging/package-appimage.sh \
    && cp target/release/SSU-x86_64.AppImage /build/SSU-x86_64.AppImage
