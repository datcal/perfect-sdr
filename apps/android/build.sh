#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Builds the app for Android phones and tablets. Prints the path of the finished APK. Needs no Gradle.
#
#   apps/android/build.sh              for real devices (ARM, 64 bit)
#   apps/android/build.sh emulator     for the emulator on a PC (x86, 64 bit)
#
# "adb install -r FILE" puts one of these two on a device. They are signed with a key that is made on this computer, which
# is good for trying only: Android refuses an update that was signed with another key.
#
#   apps/android/build.sh release      for real devices, with the license texts, but not signed. Needs cargo-about
#   apps/android/build.sh sign IN OUT  signs that one with the real key, see README.md: ANDROID_KEYS is the path of the
#                                      keystore and ANDROID_KEYS_PASSWORD its password
#
# Needs: rustup target add aarch64-linux-android x86_64-linux-android, a JDK, and in ANDROID_HOME the platform 36, the
# build tools 36 and an NDK of version 28 or newer, which makes libraries for devices with memory pages of 16 KB.
set -euo pipefail
cd "$(dirname "$0")/../.."

what=${1:-}
: "${ANDROID_HOME:?is the folder of the Android SDK}"
tools="$ANDROID_HOME/build-tools/36.0.0"

if [ "$what" = sign ]; then
  : "${ANDROID_KEYS:?is the path of the keystore}" "${ANDROID_KEYS_PASSWORD:?is its password}"
  "$tools/apksigner" sign --ks "$ANDROID_KEYS" --ks-type PKCS12 --ks-pass env:ANDROID_KEYS_PASSWORD \
    --v4-signing-enabled false --out "$3" "$2"
  "$tools/apksigner" verify "$3"
  exit
fi

case $what in
  "" | release) target=aarch64-linux-android abi=arm64-v8a ;;
  emulator) target=x86_64-linux-android abi=x86_64 ;;
  *) echo "The first lines of $0 say how to use it" >&2 && exit 2 ;;
esac
oldest=26 # Android 8, the first one with the sound system AAudio.
newest=36 # Google Play asks for it.
platform="$ANDROID_HOME/platforms/android-$newest/android.jar"
ndk=${ANDROID_NDK_HOME:-$(find "$ANDROID_HOME/ndk" -mindepth 1 -maxdepth 1 | sort -V | tail -n 1)}
bin=$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)

name=${target//-/_}
export "CARGO_TARGET_${name^^}_LINKER=$bin/$target$oldest-clang"
export "CC_$name=$bin/$target$oldest-clang" "CXX_$name=$bin/$target$oldest-clang++" "AR_$name=$bin/llvm-ar"
# Android can only load a library.
cargo rustc --locked --release -p perfect-sdr --lib --crate-type cdylib --target "$target" >&2

targets=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
version=$(cargo pkgid -p perfect-sdr)
version=${version##*[#@]}
# 1.2.3 becomes 1002003. Android installs only higher numbers over an older app.
IFS=. read -r major minor patch <<< "${version%%[-+]*}"
number=$((major * 1000000 + minor * 1000 + patch))

folder="$targets/android/$abi"
rm -rf "$folder"
mkdir -p "$folder/lib/$abi" "$folder/assets/licenses"
cp LICENSE LICENSES/Apache-2.0.txt "$folder/assets/licenses/"
cp apps/desktop/assets/land.LICENSE.txt "$folder/assets/licenses/world-map.txt"
if [ "$what" = release ]; then
  cargo about generate --locked --fail -c packaging/about.toml --manifest-path apps/desktop/Cargo.toml \
    --target "$target" -o "$folder/assets/licenses/libraries.txt" packaging/licenses.hbs >&2
fi
"$bin/llvm-strip" --strip-unneeded -o "$folder/lib/$abi/libperfect_sdr.so" "$targets/$target/release/libperfect_sdr.so"
"$tools/aapt2" compile --dir apps/android/res -o "$folder/res.zip"
"$tools/aapt2" link -I "$platform" --manifest apps/android/AndroidManifest.xml -o "$folder/app.apk" \
  -A "$folder/assets" --min-sdk-version "$oldest" --target-sdk-version "$newest" --version-code "$number" --version-name "$version" \
  "$folder/res.zip"
# Not compressed, so that Android loads the library out of the file.
(cd "$folder" && zip -q -0 -r app.apk lib)
apk="$targets/android/perfect-sdr-$version-android-$abi.apk"
"$tools/zipalign" -f -P 16 4 "$folder/app.apk" "$apk"

if [ "$what" != release ]; then
  keys="$targets/android/trial.keystore"
  if [ ! -f "$keys" ]; then
    keytool -genkeypair -keystore "$keys" -alias trial -keyalg RSA -keysize 2048 -validity 10000 \
      -storepass android -dname "CN=Perfect SDR trial" >&2
  fi
  "$tools/apksigner" sign --ks "$keys" --ks-pass pass:android --v4-signing-enabled false "$apk"
fi
echo "$apk"
