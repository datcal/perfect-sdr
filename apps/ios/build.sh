#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Builds the app for an iPad or iPhone, on a Mac with Xcode. Prints the path of the finished app.
#
#   apps/ios/build.sh simulator        for the simulator
#   apps/ios/build.sh TEAM DEVICE      for an iPad or iPhone that is connected, and installs it there
#
# TEAM is the ID of the Apple team in Xcode, DEVICE the one that "xcrun devicectl list devices" shows. A free Apple
# account is enough, but then the app runs for 7 days and has to be installed again.
# Needs: rustup target add aarch64-apple-ios aarch64-apple-ios-sim, and for a real device: brew install xcodegen
set -euo pipefail
cd "$(dirname "$0")/../.."

# Shaders are compiled when the app starts, so that Xcode's separate Metal toolchain is not needed.
options=(--locked -p perfect-sdr --features gpui_platform/runtime_shaders)
export IPHONEOS_DEPLOYMENT_TARGET=17.0
targets=$(cargo metadata --format-version 1 --no-deps | plutil -extract target_directory raw -)
version=$(cargo pkgid -p perfect-sdr)
version=${version##*[#@]}

information() {
  sed -e "s/@VERSION@/$version/" -e "s/@PLATFORM@/$1/" apps/ios/Info.plist > "$2/Info.plist"
  plutil -lint -s "$2/Info.plist"
}

if [ "${1:-}" = simulator ]; then
  cargo build "${options[@]}" --target aarch64-apple-ios-sim
  folder="$targets/aarch64-apple-ios-sim/debug"
  app="$folder/Perfect SDR.app"
  rm -rf "$app"
  mkdir -p "$app"
  information iPhoneSimulator "$app"
  # The full path, because actool may still work in the folder of another build.
  xcrun actool "$PWD/apps/ios/Assets.xcassets" --compile "$app" --app-icon AppIcon --platform iphonesimulator \
    --minimum-deployment-target "$IPHONEOS_DEPLOYMENT_TARGET" --target-device iphone --target-device ipad \
    --output-partial-info-plist "$folder/icon.plist" --errors --warnings \
    --output-format human-readable-text >&2
  /usr/libexec/PlistBuddy -c "Merge $folder/icon.plist" "$app/Info.plist"
  cp "$folder/perfect-sdr" "$app/"
  codesign --force --sign - "$app"
elif [ $# = 2 ]; then
  cargo build "${options[@]}" --release --target aarch64-apple-ios
  export TEAM=$1 FOLDER="$targets/ipad" PROGRAM="$targets/aarch64-apple-ios/release/perfect-sdr"
  export BUNDLE=${BUNDLE:-io.github.datcal.perfect-sdr}
  mkdir -p "$FOLDER"
  information iPhoneOS "$FOLDER"
  plutil -replace CFBundleIdentifier -string "$BUNDLE" "$FOLDER/Info.plist"
  app="$FOLDER/build/Build/Products/Release-iphoneos/perfect-sdr.app"
  # Xcode does not notice a new program inside, and would leave it without a signature.
  rm -rf "$app"
  # Xcode looks for the icon beside the project.
  rm -rf "$FOLDER/Assets.xcassets"
  cp -R apps/ios/Assets.xcassets "$FOLDER/"
  xcodegen generate --quiet --spec apps/ios/project.yml --project "$FOLDER"
  xcodebuild -quiet -project "$FOLDER/PerfectSDR.xcodeproj" -scheme PerfectSDR -configuration Release \
    -destination "id=$2" -derivedDataPath "$FOLDER/build" -allowProvisioningUpdates build
  codesign --verify --strict "$app"
  xcrun devicectl device install app --device "$2" "$app"
else
  sed -n '3,11s/^# \{0,1\}//p' "$0"
  exit 2
fi
echo "$app"
