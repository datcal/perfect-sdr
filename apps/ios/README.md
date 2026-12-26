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
| [`store/en-US`](store/en-US) | The texts of the App Store, one file per field, and the notes for the review. `release_notes.txt` stays empty until the second version, because Apple takes no news in the first |
| [`store/app_store.py`](store/app_store.py) | Sends the texts and the pictures to App Store Connect |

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

Each release goes to TestFlight by itself: after the downloads are published, the workflow
[`ios.yml`](../../.github/workflows/ios.yml)

1. builds the app on GitHub's Mac, without any access to the Apple account,
2. signs it and uploads it to App Store Connect, where it appears in TestFlight,
3. prepares the version in App Store Connect with [`app_store.py`](store/app_store.py): the build, the texts and the notes
   for the review.

It never submits a version for review and never releases one. A person does both on the website of
[App Store Connect](https://appstoreconnect.apple.com). While a version is with Apple, step 3 changes nothing.

Without the variable `APPLE_TEAM_ID` only step 1 runs. To repeat a run or to try the build, start the workflow under Actions by
hand, with the tag of a version or without one.

### Set it up once

You need a paid membership in the Apple Developer Program.

1. On [Certificates, Identifiers & Profiles](https://developer.apple.com/account/resources/identifiers/list) register the
   App ID `io.github.datcal.perfect-sdr`.
2. In App Store Connect accept the agreements and make the record of the app with this ID, for iOS, in English (U.S.).
3. In the tab TestFlight make a group of internal testers with automatic distribution. They get each build without a review.
4. Under Users and Access, Integrations make a team key for the App Store Connect API with the role Admin. Only this role can
   sign with the certificate that Apple keeps, so no certificate has to be stored anywhere. The key can be downloaded once.
5. In the settings of the repository on GitHub, under Environments, make `app-store`. Limit its deployment branches to `main`, and
   add the secrets `ASC_KEY` (the whole content of the .p8 file), `ASC_KEY_ID` and `ASC_ISSUER`.
6. Under Secrets and variables, Actions, Variables add `APPLE_TEAM_ID`. This switches steps 2 and 3 on.
7. Start the workflow by hand with the tag of the newest release. Tags before this workflow existed cannot be built with it.
8. Enter on the website what the script leaves out: the privacy answers, the age rating, the category, the price, the countries,
   the copyright and whom Apple can call about the review.

Whoever has the key can do everything in the Apple account. If it gets out, revoke it in App Store Connect at once.

### On your own Mac

```sh
apps/ios/build.sh archive        # builds it without a signature, to try whether that works
apps/ios/build.sh store TEAM     # makes the signed file, to look at it
export ASC_KEY=~/path/to/AuthKey_ID.p8 ASC_KEY_ID=ID ASC_ISSUER=ISSUER
apps/ios/build.sh upload TEAM    # makes it and uploads it
apps/ios/store/app_store.py pictures FOLDER    # sends the pictures, see store/README.md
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
