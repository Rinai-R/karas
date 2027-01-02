#!/usr/bin/env bash
# Builds Karas for this processor into dist/Karas-Linux-<arch>.AppImage.
#
# It needs a glibc as new as the one here, so build it on the oldest system that is to run it.
set -euo pipefail
cd "$(dirname "$0")"
arch=$(uname -m)
case "$arch" in
  x86_64)
    tool=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64)
    tool=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "there is no package for $arch" >&2; exit 2 ;;
esac

KARAS_STABLE=1 cargo build --locked --release --bin Karas

id=cn.rinai.karas.gpui
dir=dist/Karas.AppDir
rm -rf "$dir"
mkdir -p "$dir/usr/"{bin,lib,share/applications,share/icons/hicolor/256x256/apps}
install -m 755 "${CARGO_TARGET_DIR:-target}/release/Karas" "$dir/usr/bin/Karas"
strip --strip-debug "$dir/usr/bin/Karas"
# Not every desktop has these. The rest, such as the graphics driver, has to be the system's own.
libs=$(ldd "$dir/usr/bin/Karas" | awk '/libxkbcommon|libxcb-xkb/ { print $3 }')
[ -n "$libs" ] || { echo "Karas doesn't link libxkbcommon any more: change this script" >&2; exit 1; }
cp -L $libs "$dir/usr/lib/"
patchelf --force-rpath --set-rpath '$ORIGIN/../lib' "$dir/usr/bin/Karas"
for lib in "$dir"/usr/lib/*; do patchelf --force-rpath --set-rpath '$ORIGIN' "$lib"; done

cp assets/app-icon/Karas-256.png "$dir/$id.png"
cp "$dir/$id.png" "$dir/usr/share/icons/hicolor/256x256/apps/"
cp packaging/karas.desktop "$dir/usr/share/applications/$id.desktop"
cp ../LICENSE assets/syntaxes/LICENSE-TypeScript.txt "$dir/usr/share/"
ln -s "usr/share/applications/$id.desktop" "$dir/$id.desktop"
ln -s usr/bin/Karas "$dir/AppRun"

# fetch <url> <sha256> <file>
fetch() {
  echo "$2  $3" | sha256sum --check --status 2> /dev/null || curl -fsSL --retry 3 "$1" -o "$3"
  echo "$2  $3" | sha256sum --check --quiet
}
github=https://github.com/AppImage
fetch "$github/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" "$tool" dist/appimagetool
fetch "$github/type2-runtime/releases/download/20251108/runtime-$arch" "$runtime" dist/appimage-runtime
chmod +x dist/appimagetool
image=dist/Karas-Linux-$arch.AppImage
rm -f "$image"
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 dist/appimagetool --no-appstream --runtime-file dist/appimage-runtime "$dir" "$image"
ls -lh "$image"
