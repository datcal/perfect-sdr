#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Makes the .deb, .rpm, AppImage and Flatpak out of the folder dist/NAME, for package.sh. Usage: packaging/linux.sh NAME
# Needs the Debian or Ubuntu packages curl, dpkg-dev, flatpak, librsvg2-common, patchelf, rpm and squashfs-tools.
# The system it runs on is the oldest one the packages work on, because of its C library.
set -euo pipefail
cd "$(dirname "$0")/.."

name=$1
from=$PWD/dist/$name
out=$PWD/dist/$name
id=io.github.datcal.perfect-sdr
arch=$(uname -m)
version=$(cargo pkgid -p perfect-sdr)
version=${version##*[#@]}
summary="Software-defined radio for ham radio operators"
site=https://github.com/perfect-sdr/perfect-sdr
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# What a package puts into /usr.
usr=$work/root/usr
mkdir -p "$usr/share/doc/perfect-sdr"
cp -r "$from/bin" "$from/share" "$usr/"
cp -r "$from/README.md" "$from/LICENSE" "$from/LICENSES" "$usr/share/doc/perfect-sdr/"

# Libraries the program is linked to are found by the tools. Vulkan is only looked for at the start, so it is named here.
# rtl-sdr brings the udev rules that give access to a stick.
echo ".deb"
mkdir -p "$work/deb/debian" "$work/root/DEBIAN"
touch "$work/deb/debian/control"
libraries=$(cd "$work/deb" && dpkg-shlibdeps -O "$usr/bin/perfect-sdr" | sed -n 's/^shlibs:Depends=//p')
cat > "$work/root/DEBIAN/control" <<EOF
Package: perfect-sdr
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: datcal <datcal@users.noreply.github.com>
Installed-Size: $(du -sk "$usr" | cut -f1)
Depends: $libraries, libvulkan1
Recommends: mesa-vulkan-drivers, rtl-sdr
Section: hamradio
Priority: optional
Homepage: $site
Description: $summary
 Receives with RTL-SDR sticks on USB and over the network, with a live
 spectrum and waterfall.
EOF
dpkg-deb --root-owner-group -Zxz --build "$work/root" "$out.deb"
rm -r "$work/root/DEBIAN"

echo ".rpm"
cat > "$work/perfect-sdr.spec" <<EOF
Name: perfect-sdr
Version: $version
Release: 1
Summary: $summary
License: MPL-2.0
URL: $site
Requires: libvulkan.so.1()(64bit)
Recommends: mesa-vulkan-drivers
Recommends: rtl-sdr
%description
Receives with RTL-SDR sticks on USB and over the network, with a live
spectrum and waterfall.
%install
cp -r "$work/root/." "%{buildroot}/"
%files
/usr/bin/perfect-sdr
/usr/share/applications/perfect-sdr.desktop
/usr/share/icons/hicolor/*/apps/perfect-sdr.*
%doc /usr/share/doc/perfect-sdr
EOF
rpmbuild -bb --quiet --define "_topdir $work/rpm" --define "debug_package %{nil}" --define "_build_id_links none" \
  --define "__os_install_post %{nil}" --define "_docdir /usr/share/doc" "$work/perfect-sdr.spec"
cp "$work"/rpm/RPMS/*/*.rpm "$out.rpm"

echo "AppImage"
app=$work/app
mkdir -p "$app/usr/lib"
cp -r "$usr/." "$app/usr/"
# These are missing on some systems. The other libraries belong to every desktop and have to fit its drivers and settings.
ldd "$app/usr/bin/perfect-sdr" | awk '/libxkbcommon|libxcb-xkb/ { print $3 }' | xargs -r cp -Lt "$app/usr/lib"
for package in libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1; do
  cp "/usr/share/doc/$package/copyright" "$app/usr/share/doc/perfect-sdr/LICENSES/$package.txt"
done
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/perfect-sdr"
for library in "$app"/usr/lib/*; do patchelf --set-rpath '$ORIGIN' "$library"; done
ln -s usr/bin/perfect-sdr "$app/AppRun"
cp "$app/usr/share/applications/perfect-sdr.desktop" "$app/"
cp "$app/usr/share/icons/hicolor/256x256/apps/perfect-sdr.png" "$app/"
ln -s perfect-sdr.png "$app/.DirIcon"
# The small program at the start of an AppImage that opens the rest, from the AppImage project (MIT license).
case $arch in
  x86_64) sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
esac
curl -fsSL --retry 3 -o "$work/runtime" \
  "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch"
echo "$sum  $work/runtime" | sha256sum -c
mksquashfs "$app" "$work/app.squashfs" -root-owned -noappend -comp zstd -quiet -no-progress
cat "$work/runtime" "$work/app.squashfs" > "$out.AppImage"
chmod +x "$out.AppImage"

echo "Flatpak"
flat=$work/flat
mkdir -p "$flat/files" "$flat/var"
cp -r "$usr/." "$flat/files/"
# Flatpak only shows what is named after the app, and no icon above 512.
rm -r "$flat/files/share/icons/hicolor/1024x1024"
find "$flat/files/share/applications" "$flat/files/share/icons" -type f | while read -r file; do
  mv "$file" "$(dirname "$file")/$id.${file##*.}"
done
sed -i "s/^Icon=.*/Icon=$id/" "$flat/files/share/applications/$id.desktop"
cat > "$flat/metadata" <<EOF
[Application]
name=$id
runtime=org.freedesktop.Platform/$arch/26.08
sdk=org.freedesktop.Sdk/$arch/26.08
EOF
# All devices, because Flatpak has no way yet to allow only the USB sticks that works everywhere.
flatpak build-finish "$flat" --command=perfect-sdr --share=network --share=ipc --socket=wayland \
  --socket=fallback-x11 --socket=pulseaudio --device=all --filesystem=xdg-music
flatpak build-export --arch="$arch" "$work/repo" "$flat" stable
flatpak build-bundle --arch="$arch" --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$work/repo" "$out.flatpak" "$id" stable
