#!/usr/bin/env bash
# Package the current build environment into an x86_64 AppImage.
# Release builds run this inside packaging/Dockerfile (Debian 12 baseline).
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

tools=(/usr/bin/grim /usr/bin/slurp /usr/bin/wl-copy /usr/bin/cat)
for tool in "${tools[@]}"; do
    if [[ ! -x $tool ]]; then
        echo "Missing required build/runtime tool: $tool" >&2
        exit 1
    fi
done

if ! /usr/bin/grim -h 2>&1 | grep -q -- '-T <identifier>'; then
    echo "Packaging requires grim 1.5 or newer for isolated window capture." >&2
    exit 1
fi

libdir=
for dir in /usr/lib/x86_64-linux-gnu /usr/lib64 /usr/lib; do
    if [[ -e $dir/libtesseract.so.5 ]]; then
        libdir=$dir
        break
    fi
done
if [[ -z $libdir ]]; then
    echo "Missing required OCR library: libtesseract.so.5" >&2
    exit 1
fi
ocr="$libdir/libtesseract.so.5"

eng=
for file in \
    /usr/share/tessdata/eng.traineddata \
    /usr/share/tesseract-ocr/5/tessdata/eng.traineddata \
    /usr/share/tesseract-ocr/4.00/tessdata/eng.traineddata; do
    if [[ -f $file ]]; then
        eng=$file
        break
    fi
done
if [[ -z $eng ]]; then
    echo "Missing required OCR language data: eng.traineddata" >&2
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
install -m 755 target/release/ssu "${tools[@]}" "$root/usr/bin/"
cp "$eng" "$root/usr/share/tessdata/"
cp -L "$ocr" "$root/usr/lib/"

# Resolve baseline libraries instead of copying this CPU's optimized hwcaps
# variants. Keep the system loader, glibc and graphics driver stack on the host.
ldd "${tools[@]}" "$ocr" "$root/usr/bin/ssu" > "$stage/linked"
if grep -q 'not found' "$stage/linked"; then
    cat "$stage/linked" >&2
    exit 1
fi
awk '$2 == "=>" && $3 ~ /^\// {print $1 "\t" $3}' "$stage/linked" | sort -u > "$stage/deps"
while IFS=$'\t' read -r name source; do
    case "$name" in
        libc.so.*|libm.so.*|libmvec.so.*|libdl.so.*|libpthread.so.*|libresolv.so.*|librt.so.*|libutil.so.*|libanl.so.*|ld-linux*|libnss_*.so.*) continue ;;
    esac
    cp -L "$source" "$root/usr/lib/$name"
done < "$stage/deps"

# Do not leak bundled libraries into host tools or the graphics stack through
# a global LD_LIBRARY_PATH. Give bundled helpers a private search path and let
# each bundled library resolve its neighbours from its own directory.
if ! command -v patchelf >/dev/null 2>&1; then
    echo "Missing required build tool: patchelf" >&2
    exit 1
fi
for helper in grim slurp wl-copy; do
    patchelf --set-rpath "\$ORIGIN/../lib" "$root/usr/bin/$helper"
done
while IFS= read -r -d '' library; do
    patchelf --set-rpath "\$ORIGIN" "$library"
done < <(find "$root/usr/lib" -maxdepth 1 -type f -name '*.so*' -print0)

# Keep a package inventory and available license notices for the libraries shipped.
{
    printf '%s\n' "${tools[@]}" "$eng" "$ocr"
    cut -f2 "$stage/deps"
} | sort -u > "$stage/sources"
if command -v dpkg-query >/dev/null 2>&1; then
    : > "$stage/packages"
    while IFS= read -r file; do
        real=$(readlink -f -- "$file")
        owner=$(dpkg-query -S "$real" 2>/dev/null | head -n 1 | cut -d: -f1 || true)
        if [[ -z $owner ]]; then
            owner=$(dpkg-query -S "$file" 2>/dev/null | head -n 1 | cut -d: -f1 || true)
        fi
        if [[ -n $owner ]]; then
            printf '%s\n' "$owner" >> "$stage/packages"
        fi
    done < "$stage/sources"
    sort -u "$stage/packages" -o "$stage/packages"
    : > "$root/usr/share/packages.txt"
    while IFS= read -r pkg; do
        dpkg-query -W -f='${Package} ${Version}\n' "$pkg" >> "$root/usr/share/packages.txt"
        copyright="/usr/share/doc/$pkg/copyright"
        if [[ -f $copyright ]]; then
            mkdir -p "$root/usr/share/licenses/$pkg"
            cp "$copyright" "$root/usr/share/licenses/$pkg/copyright"
        fi
    done < "$stage/packages"
    # The Docker build compiles grim from source, outside dpkg.
    if ! dpkg-query -S /usr/bin/grim >/dev/null 2>&1; then
        printf 'grim 1.5.0+ds (source)\n' >> "$root/usr/share/packages.txt"
        install -Dm644 /usr/share/doc/grim/copyright "$root/usr/share/licenses/grim/copyright"
    fi
elif command -v rpm >/dev/null 2>&1; then
    mapfile -t source_files < "$stage/sources"
    rpm -qf --qf '%{NAME}\n' "${source_files[@]}" | sort -u > "$stage/packages"
    while IFS= read -r pkg; do
        rpm -q --qf '%{NAME} %{VERSION}-%{RELEASE} %{LICENSE}\n' "$pkg" >> "$root/usr/share/packages.txt"
        if [[ -d /usr/share/licenses/$pkg ]]; then
            cp -r "/usr/share/licenses/$pkg" "$root/usr/share/licenses/"
        fi
    done < "$stage/packages"
else
    echo "Warning: no dpkg or rpm database found; skipping package inventory." >&2
fi

output=target/release/SSU-x86_64.AppImage
mksquashfs "$root" "$stage/fs" -noappend -no-progress -quiet -all-root -comp zstd
cat "$runtime" "$stage/fs" > "$stage/SSU.AppImage"
chmod +x "$stage/SSU.AppImage"
mv "$stage/SSU.AppImage" "$output"
du -h "$output"
