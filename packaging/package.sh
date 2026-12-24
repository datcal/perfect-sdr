#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Packs a finished release build into dist/. Usage: packaging/package.sh VERSION PLATFORM
# Needs cargo-about for the license texts.
set -euo pipefail
cd "$(dirname "$0")/.."

name="perfect-sdr-$1-$2"
program=perfect-sdr
[ "${OS:-}" != Windows_NT ] || program=perfect-sdr.exe

rm -rf "dist/$name"
mkdir -p "dist/$name/LICENSES"
cp README.md LICENSE "dist/$name/"
cp LICENSES/Apache-2.0.txt "dist/$name/LICENSES/"
cp apps/desktop/assets/land.LICENSE.txt "dist/$name/LICENSES/world-map.txt"
cargo about generate --locked --fail -c packaging/about.toml --manifest-path apps/desktop/Cargo.toml \
  --target "$(rustc -vV | sed -n 's/^host: //p')" -o "dist/$name/LICENSES/libraries.txt" packaging/licenses.hbs

if [ "${OS:-}" = Windows_NT ]; then
  cp "target/release/$program" "dist/$name/"
  cd dist
  7z a -bso0 "$name.zip" "$name"
else
  # The same folders as in ~/.local and /usr/local, so that they can be copied there.
  icons=apps/desktop/assets/icon
  share="dist/$name/share"
  install -D -s "target/release/$program" "dist/$name/bin/$program"
  install -D -m 644 packaging/perfect-sdr.desktop "$share/applications/perfect-sdr.desktop"
  install -D -m 644 "$icons/perfect-sdr.svg" "$share/icons/hicolor/scalable/apps/perfect-sdr.svg"
  for png in "$icons"/linux/*.png; do
    size=$(basename "$png" .png)
    install -D -m 644 "$png" "$share/icons/hicolor/${size}x$size/apps/perfect-sdr.png"
  done
  cd dist
  tar -czf "$name.tar.gz" "$name"
fi
rm -r "$name"
ls -l
