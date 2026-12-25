# Perfect SDR for iPad and iPhone

The app works on an iPad and has a layout for the iPhone. It is the same program as on computers, with all
its screens, so its code is in [`apps/desktop`](../desktop) and the shared crates in [`crates`](../../crates). This
folder has what only these two need to build and install it:

| File | What it does |
|---|---|
| [`build.sh`](build.sh) | Builds the app, for the simulator or for your iPad or iPhone, and installs it there |
| [`project.yml`](project.yml) | The Xcode project that signs the app |
| [`Assets.xcassets`](Assets.xcassets) | The app icon, for the normal, dark and tinted home screen |
| [`Info.plist`](Info.plist) | What iPadOS and iOS have to know about the app, such as its name and the permissions it asks for |
| [`store`](store) | Makes the pictures for the App Store |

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

## Not there yet

- A test on a real iPhone.
- A download. Until then everyone has to build the app.

## Rules

- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for iOS.
- Signing certificates, provisioning profiles and App Store Connect keys never go into the repository; `.gitignore` excludes them.
