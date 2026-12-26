# Perfect SDR for Android

An early version for phones and tablets with Android 8 or newer. It is the same program as on computers and on the
iPad, so its code is in [`apps/desktop`](../desktop) and the shared crates in [`crates`](../../crates). It shows the
layouts that were made for the iPhone and the iPad. This folder has what only Android needs to build it:

| File | What it does |
|---|---|
| [`build.sh`](build.sh) | Builds and signs the app, for real devices or for the emulator |
| [`AndroidManifest.xml`](AndroidManifest.xml) | What Android has to know about the app, such as its name and the permissions it asks for |
| [`res`](res) | The app icon and the colors at the start |

GPUI, the library for the windows, does not know Android. The part that is missing is our own crate
[`crates/android`](../../crates/android): the window, touches, keys, the clipboard and the keyboard on the screen.

## Build it

The first lines of [`build.sh`](build.sh) list what it needs. It works on Linux and on a Mac, without Android Studio.

```sh
apps/android/build.sh            # for real devices
apps/android/build.sh emulator   # for the emulator on a PC
adb install -r FILE              # FILE is the path it printed
```

## What is missing

- Radios on USB. Android gives access to them only after a question to the user.
- Sound while another app is in front.
- The microphone.
- Choosing files, and a folder for recordings that other apps can open.
- Letters that a keyboard composes from several keys, and suggestions.

## Rules

- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for Android.
- Keystores and passwords never go into the repository; `.gitignore` excludes keystores.
