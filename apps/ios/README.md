# Perfect SDR for iPad and iPhone

The app works on an iPad and has a layout for the iPhone. It is the same program as on computers, with all
its screens, so its code is in [`apps/desktop`](../desktop) and the shared crates in [`crates`](../../crates). This
folder has what only these two need to build and install it:

| File | What it does |
|---|---|
| [`build.sh`](build.sh) | Builds the app, for the simulator, for your iPad or iPhone, or for the App Store |
| [`project.yml`](project.yml) | The Xcode project that signs the app |
| [`Assets.xcassets`](Assets.xcassets) | The app icon, for the normal, dark and tinted home screen |
| [`Info.plist`](Info.plist) | What iPadOS and iOS have to know about the app, such as its name and the permissions it asks for |
| [`store`](store) | Makes the pictures for the App Store |
| [`PrivacyInfo.xcprivacy`](PrivacyInfo.xcprivacy) | What Apple wants to know about data and some functions of the system |
| [`store/en-US`](store/en-US) | The texts of the App Store, one file per field, and the notes for the review |

What the app asks the system for, such as sound, files and touches, is in [`apps/desktop/src/ios.rs`](../desktop/src/ios.rs).
The layout for the iPhone is in [`apps/desktop/src/phone.rs`](../desktop/src/phone.rs). It shows one screen at a time, and is
used in every window whose shorter side is less than 500 points.

## Build it

You need a Mac with Xcode and [Rust](https://rustup.rs). The first lines of [`build.sh`](build.sh) list the rest.

```sh
apps/ios/build.sh simulator      # for the simulator
apps/ios/build.sh TEAM DEVICE    # for your own iPad or iPhone
```

What works and what an iPad cannot do is in the [README](../../README.md#ipad-and-iphone).

## For the App Store

This needs a paid membership in the Apple Developer Program, the app record in App Store Connect, and a key for its API.
The key stays outside of the repository.

```sh
apps/ios/build.sh store TEAM     # makes the file, to look at it
export ASC_KEY=~/path/to/AuthKey_ID.p8 ASC_KEY_ID=ID ASC_ISSUER=ISSUER
apps/ios/build.sh upload TEAM    # makes it and uploads it
```

Build from the commit with the tag of a release, or the app shows the commit behind its version. The number of the build
is the time in UTC.

**Encryption.** The app brings its own library for encrypted connections, rustls. Apple
[wants no documents](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)
for that outside of France, so `Info.plist` says that none are needed, and France must not be among the countries in App Store
Connect. To add France, upload the French declaration first and change `ITSAppUsesNonExemptEncryption`.

## Rules

- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for iOS.
- Signing certificates, provisioning profiles and App Store Connect keys never go into the repository; `.gitignore` excludes them.
