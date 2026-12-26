#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Builds the app for Android phones and tablets. Prints the path of the finished APK. Needs no Gradle.
#
#   apps/android/build.sh              for real devices (ARM, 64 bit)
#   apps/android/build.sh emulator     for the emulator on a PC (x86, 64 bit)
#
# "adb install -r FILE" puts it on a device. Without a key it is signed with one that is made on this computer, which is
# good for trying only: Android refuses an update that was signed with another key. To sign for others, set ANDROID_KEYS to
# the path of the keystore, ANDROID_KEY to the name of the key in it and ANDROID_KEYS_PASSWORD to the password.
# Needs: rustup target add aarch64-linux-android x86_64-linux-android, a JDK, and in ANDROID_HOME the platform 36, the
# build tools 36 and an NDK of version 28 or newer, which makes libraries for devices with memory pages of 16 KB.
set -euo pipefail
cd "$(dirname "$0")/../.."

case ${1:-} in
  "") target=aarch64-linux-android abi=arm64-v8a ;;
  emulator) target=x86_64-linux-android abi=x86_64 ;;
  *) echo "The first lines of $0 say how to use it" >&2 && exit 2 ;;
esac
: "${ANDROID_HOME:?is the folder of the Android SDK}"
oldest=26 # Android 8, the first one with the sound system AAudio.
newest=36 # Google Play asks for it.
tools="$ANDROID_HOME/build-tools/36.0.0"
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
mkdir -p "$folder/lib/$abi"
"$bin/llvm-strip" --strip-unneeded -o "$folder/lib/$abi/libperfect_sdr.so" "$targets/$target/release/libperfect_sdr.so"
"$tools/aapt2" compile --dir apps/android/res -o "$folder/res.zip"
"$tools/aapt2" link -I "$platform" --manifest apps/android/AndroidManifest.xml -o "$folder/app.apk" \
  --min-sdk-version "$oldest" --target-sdk-version "$newest" --version-code "$number" --version-name "$version" \
  "$folder/res.zip"
# Not compressed, so that Android loads the library out of the file.
(cd "$folder" && zip -q -0 -r app.apk lib)
apk="$targets/android/perfect-sdr-$version-android-$abi.apk"
"$tools/zipalign" -f -P 16 4 "$folder/app.apk" "$apk"

keys=${ANDROID_KEYS:-$targets/android/trial.keystore}
export ANDROID_KEYS_PASSWORD=${ANDROID_KEYS_PASSWORD:-android}
if [ -z "${ANDROID_KEYS:-}" ] && [ ! -f "$keys" ]; then
  keytool -genkeypair -keystore "$keys" -alias trial -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass:env ANDROID_KEYS_PASSWORD -dname "CN=Perfect SDR trial" >&2
fi
"$tools/apksigner" sign --ks "$keys" --ks-key-alias "${ANDROID_KEY:-trial}" --ks-pass env:ANDROID_KEYS_PASSWORD "$apk"
echo "$apk"
