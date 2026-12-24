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
cp "target/release/$program" README.md LICENSE "dist/$name/"
cp LICENSES/Apache-2.0.txt "dist/$name/LICENSES/"
cp apps/desktop/assets/land.LICENSE.txt "dist/$name/LICENSES/world-map.txt"
cargo about generate --locked --fail -c packaging/about.toml --manifest-path apps/desktop/Cargo.toml \
  --target "$(rustc -vV | sed -n 's/^host: //p')" -o "dist/$name/LICENSES/libraries.txt" packaging/licenses.hbs

cd dist
if [ "${OS:-}" = Windows_NT ]; then
  7z a -bso0 "$name.zip" "$name"
else
  strip "$name/$program"
  tar -czf "$name.tar.gz" "$name"
fi
rm -r "$name"
ls -l
