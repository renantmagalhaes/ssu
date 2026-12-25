#!/usr/bin/env bash
# Build a local x86_64 AppImage on openSUSE Tumbleweed.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -m) == x86_64 ]]
# Dependency panic locations survive stripping. Use neutral paths in public builds.
flags=()
if [[ -n ${CARGO_ENCODED_RUSTFLAGS:-} ]]; then
    IFS=$'\x1f' read -r -a flags <<< "$CARGO_ENCODED_RUSTFLAGS"
elif [[ -n ${RUSTFLAGS:-} ]]; then
    read -r -a flags <<< "$RUSTFLAGS"
fi
flags+=("--remap-path-prefix=$HOME=/build/home"
        "--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/build/cargo"
        "--remap-path-prefix=$PWD=/build/ssu")
printf -v encoded '%s\x1f' "${flags[@]}"
CARGO_ENCODED_RUSTFLAGS="${encoded%$'\x1f'}" cargo build --locked --release
if grep -aFq -- "$HOME/" target/release/ssu; then
    echo "The release binary still contains the build user's home path." >&2
    exit 1
fi
runtime=target/runtime-x86_64
if [[ ! -f $runtime ]]; then
    curl -fL https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 -o "$runtime"
fi
# Fail closed when the rolling upstream asset changes.
echo "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  $runtime" | sha256sum --check
stage=$(mktemp -d target/ssu-stage.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
root="$stage/SSU.AppDir"
mkdir -p "$root"/usr/{bin,lib,share/{tessdata,licenses}}
install -m 755 packaging/AppRun "$root/"
cp packaging/ssu.{desktop,svg} "$root/"
ln -s ssu.svg "$root/.DirIcon"
install -m 755 target/release/ssu /usr/bin/{grim,slurp,wl-copy,cat} "$root/usr/bin/"
cp /usr/share/tessdata/eng.traineddata "$root/usr/share/tessdata/"

# Resolve baseline libraries instead of copying this CPU's optimized hwcaps
# variants. Keep the system loader, glibc and graphics driver stack on the host.
ocr=/usr/lib64/libtesseract.so.5
cp -L "$ocr" "$root/usr/lib/"
ldd "$ocr" "$root"/usr/bin/* > "$stage/linked"
if grep 'not found' "$stage/linked"; then exit 1; fi
awk '$2 == "=>" && $3 ~ /^\// {print $1}' "$stage/linked" | sort -u > "$stage/deps"
while read -r name; do
    case "$name" in
        libc.so.*|libm.so.*|libdl.so.*|libpthread.so.*|libresolv.so.*|librt.so.*) continue ;;
    esac
    cp -L "/usr/lib64/$name" "$root/usr/lib/"
done < "$stage/deps"

# Keep a package inventory and available RPM license notices for local builds.
mapfile -t libs < <(sed "s@^@/usr/lib64/@" "$stage/deps")
rpm -qf --qf '%{NAME}\n' /usr/bin/{grim,slurp,wl-copy,cat} /usr/share/tessdata/eng.traineddata \
    /usr/lib64/libtesseract.so.5 "${libs[@]}" | sort -u > "$stage/packages"
while read -r pkg; do
    rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE} %{LICENSE}\n' "$pkg" >> "$root/usr/share/packages.txt"
    if [[ -d /usr/share/licenses/$pkg ]]; then
        cp -r "/usr/share/licenses/$pkg" "$root/usr/share/licenses/"
    fi
done < "$stage/packages"
output=target/release/SSU-x86_64.AppImage
mksquashfs "$root" "$stage/fs" -noappend -no-progress -quiet -all-root -comp zstd
cat "$runtime" "$stage/fs" > "$stage/SSU.AppImage"
chmod +x "$stage/SSU.AppImage"
mv "$stage/SSU.AppImage" "$output"
du -h "$output"
