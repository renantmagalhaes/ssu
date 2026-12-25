#!/usr/bin/env bash
# Build the portable x86_64 AppImage using the Debian 12 baseline container.
# Requires Docker with BuildKit. The build does not run on the host toolchain,
# so the result works on openSUSE Tumbleweed and older glibc distributions.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -m) == x86_64 ]]
if ! command -v docker >/dev/null 2>&1; then
    echo "Docker is required to build the portable AppImage." >&2
    exit 1
fi
image=${SSU_BUILD_IMAGE:-ssu-portable-builder}
docker build --progress=plain --file packaging/Dockerfile --tag "$image" .
mkdir -p target/release
tmp=$(mktemp target/release/.SSU-x86_64.AppImage.XXXXXXXX)
trap 'rm -f "$tmp"' EXIT
docker run --rm --entrypoint cat "$image" /build/SSU-x86_64.AppImage > "$tmp"
if [[ ! -s $tmp ]]; then
    echo "The container did not produce an AppImage." >&2
    exit 1
fi
chmod 755 "$tmp"
mv "$tmp" target/release/SSU-x86_64.AppImage
trap - EXIT
du -h target/release/SSU-x86_64.AppImage
