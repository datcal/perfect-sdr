#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Builds the app for an iPad or iPhone, on a Mac with Xcode. Prints the path of the finished app.
#
#   apps/ios/build.sh simulator        for the simulator
#   apps/ios/build.sh TEAM DEVICE      for an iPad or iPhone that is connected, and installs it there
#   apps/ios/build.sh store TEAM       for the App Store, and makes the file to upload
#   apps/ios/build.sh upload TEAM      the same, and uploads it to App Store Connect
#
# TEAM is the ID of the Apple team in Xcode, DEVICE the one that "xcrun devicectl list devices" shows. A free Apple
# account is enough, but then the app runs for 7 days and has to be installed again. The App Store needs a paid one.
# To upload, set ASC_KEY to the path of the App Store Connect key (.p8), ASC_KEY_ID to its ID and ASC_ISSUER to the issuer.
# With PERFECT_SDR_REPORTS set to an address for error reports the app can send them there, see docs/errors.md.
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
  sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/${build:-$version}/" -e "s/@PLATFORM@/$1/" apps/ios/Info.plist > "$2/Info.plist"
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
  cp "$folder/perfect-sdr" apps/ios/PrivacyInfo.xcprivacy "$app/"
  codesign --force --sign - "$app"
elif [ $# = 2 ]; then
  case $1 in
    store | upload) team=$2 ;;
    *) team=$1 ;;
  esac
  if [ "$1" = upload ]; then
    : "${ASC_KEY:?is the path of the App Store Connect key}" "${ASC_KEY_ID:?is missing}" "${ASC_ISSUER:?is missing}"
    [ -f "$ASC_KEY" ] || { echo "There is no key at $ASC_KEY" >&2; exit 1; }
  fi
  if [ "$team" = "$2" ]; then
    # Every upload needs a higher number than the one before.
    build=$(date -u +%Y%m%d%H%M)
    # Otherwise the app shows that it was built between two releases.
    if [ -z "$(git status --porcelain)" ] && git tag --points-at HEAD | grep -qx "v$version"; then
      export PERFECT_SDR_RELEASE="v$version"
    fi
  fi
  cargo build "${options[@]}" --release --target aarch64-apple-ios
  export TEAM=$team FOLDER="$targets/ipad" PROGRAM="$targets/aarch64-apple-ios/release/perfect-sdr"
  export BUNDLE=${BUNDLE:-io.github.datcal.perfect-sdr}
  mkdir -p "$FOLDER"
  information iPhoneOS "$FOLDER"
  plutil -replace CFBundleIdentifier -string "$BUNDLE" "$FOLDER/Info.plist"
  # Xcode looks for the icon and the statement on data beside the project.
  rm -rf "$FOLDER/Assets.xcassets"
  cp -R apps/ios/Assets.xcassets apps/ios/PrivacyInfo.xcprivacy "$FOLDER/"
  xcodegen generate --quiet --spec apps/ios/project.yml --project "$FOLDER"
  project=(-project "$FOLDER/PerfectSDR.xcodeproj" -scheme PerfectSDR -configuration Release)
  if [ "$team" = "$2" ]; then
    # With a key Xcode needs nobody who is signed in.
    access=(-allowProvisioningUpdates)
    if [ -n "${ASC_KEY:-}" ]; then
      access+=(-authenticationKeyPath "$ASC_KEY" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER")
    fi
    way=export
    [ "$1" = store ] || way=upload
    cat > "$FOLDER/export.plist" << END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key>
	<string>app-store-connect</string>
	<key>destination</key>
	<string>$way</string>
	<key>teamID</key>
	<string>$team</string>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
</dict>
</plist>
END
    app="$FOLDER/store"
    rm -rf "$app" "$FOLDER/PerfectSDR.xcarchive"
    xcodebuild -quiet "${project[@]}" -destination generic/platform=iOS -derivedDataPath "$FOLDER/build" \
      -archivePath "$FOLDER/PerfectSDR.xcarchive" "${access[@]}" archive
    xcodebuild -exportArchive -archivePath "$FOLDER/PerfectSDR.xcarchive" -exportPath "$app" \
      -exportOptionsPlist "$FOLDER/export.plist" "${access[@]}"
    echo "Version $version, build $build"
  else
    app="$FOLDER/build/Build/Products/Release-iphoneos/perfect-sdr.app"
    # Xcode does not notice a new program inside, and would leave it without a signature.
    rm -rf "$app"
    xcodebuild -quiet "${project[@]}" -destination "id=$2" -derivedDataPath "$FOLDER/build" -allowProvisioningUpdates build
    codesign --verify --strict "$app"
    xcrun devicectl device install app --device "$2" "$app"
  fi
else
  sed -n '3,15s/^# \{0,1\}//p' "$0"
  exit 2
fi
echo "$app"
