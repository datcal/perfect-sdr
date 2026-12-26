# Perfect SDR for Android

An early version for phones and tablets with Android 8 or newer. It is the same program as on computers and on the
iPad, so its code is in [`apps/desktop`](../desktop) and the shared crates in [`crates`](../../crates). It shows the
layouts that were made for the iPhone and the iPad. This folder has what only Android needs to build it:

| File | What it does |
|---|---|
| [`build.sh`](build.sh) | Builds and signs the app, for real devices or for the emulator |
| [`make_key.sh`](make_key.sh) | Makes the key that signs the releases, once |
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

## In each release

[`release.yml`](../../.github/workflows/release.yml) calls [`android.yml`](../../.github/workflows/android.yml), which builds
the app without the key, signs it in a second job and attaches the `.apk` to the downloads. Without the variable
`ANDROID_KEY_FINGERPRINT` it is only built.

### Set it up once

1. On your own computer run `apps/android/make_key.sh FILE`. Keep FILE and the password in two safe places, such as a password
   manager and a backup. Without them no installed app can ever be updated.
2. In the settings of the repository on GitHub, under Environments, make `android`. Limit its deployment branches to `main`, and add
   the secrets `ANDROID_KEYS` (the output of `base64 < FILE`) and `ANDROID_KEYS_PASSWORD`.
3. Under Secrets and variables, Actions, Variables add `ANDROID_KEY_FINGERPRINT`, which the script has printed.

## What is missing

- Radios on USB. Android gives access to them only after a question to the user.
- Sound while another app is in front.
- The microphone.
- Choosing files, and a folder for recordings that other apps can open.
- Letters that a keyboard composes from several keys, and suggestions.

## Rules

- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for Android.
- Keystores and passwords never go into the repository; `.gitignore` excludes keystores.
