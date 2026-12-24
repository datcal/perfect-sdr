# Perfect SDR for iPad and iPhone

The iPad app works. It is the same program as on computers, with all its screens, so its code is in
[`apps/desktop`](../desktop) and the shared crates in [`crates`](../../crates). This folder has what only the iPad needs to
build and install it:

| File | What it does |
|---|---|
| [`build.sh`](build.sh) | Builds the app, for the simulator or for your iPad, and installs it there |
| [`project.yml`](project.yml) | The Xcode project that signs the app |
| [`Info.plist`](Info.plist) | What iPadOS has to know about the app, such as its name and the permissions it asks for |

What the app asks iPadOS for, such as sound, files and touches, is in [`apps/desktop/src/ios.rs`](../desktop/src/ios.rs).

## Build it

You need a Mac with Xcode and [Rust](https://rustup.rs). The first lines of [`build.sh`](build.sh) list the rest.

```sh
apps/ios/build.sh simulator      # for the iPad simulator
apps/ios/build.sh TEAM DEVICE    # for your own iPad
```

What works and what an iPad cannot do is in the [README](../../README.md#ipad).

## Not there yet

- The iPhone. The app needs a layout for a small screen first.
- A download. Until then everyone has to build the app.

## Rules

- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for iOS.
- Signing certificates, provisioning profiles and App Store Connect keys never go into the repository; `.gitignore` excludes them.
