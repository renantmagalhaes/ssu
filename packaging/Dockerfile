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
        libpng-dev libpixman-1-dev meson ninja-build \
        slurp \
        wl-clipboard \
        coreutils \
        libtesseract5 \
        tesseract-ocr-eng \
        squashfs-tools \
        patchelf \
    && rm -rf /var/lib/apt/lists/*

# Build grim on the same baseline. Debian 12's grim 1.4 lacks both -T and
# ext-image-copy. Only the protocol XML definitions come from Debian 13.
RUN curl -fsSL https://deb.debian.org/debian/pool/main/w/wayland-protocols/wayland-protocols_1.44-1_all.deb -o protocols.deb \
    && echo '3bbe8044f92fbf6822039064764d1d4b3a1dbb931083ab40ea189c9fd1d7a04f  protocols.deb' | sha256sum -c - \
    && dpkg -i protocols.deb \
    && curl -fsSL https://deb.debian.org/debian/pool/main/g/grim/grim_1.5.0+ds.orig.tar.xz -o grim.tar.xz \
    && echo '3146ba92e6f6c51ce1b436b0aef851ff68276764df12e0ce430cd7b145626f18  grim.tar.xz' | sha256sum -c - \
    && tar xf grim.tar.xz \
    && meson setup build-grim grim-1.5.0+ds --prefix=/usr --buildtype=release -Djpeg=disabled -Dman-pages=disabled \
    && meson install -C build-grim \
    && install -Dm644 grim-1.5.0+ds/LICENSE /usr/share/doc/grim/copyright \
    && rm -rf grim-1.5.0+ds build-grim protocols.deb grim.tar.xz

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
    cargo clean --release -p ssu \
    && HOME=/build/hosthome packaging/package-appimage.sh \
    && cp target/release/SSU-x86_64.AppImage /build/SSU-x86_64.AppImage
