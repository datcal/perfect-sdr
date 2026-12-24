# Perfect SDR for iPad and iPhone

Not started yet. The app will live here and use the shared crates in [`crates`](../../crates).

- It has to be built on a Mac with Xcode. GPUI has experimental support for iOS (`gpui_platform_ios`).
- Everything it links must pass `python3 scripts/check_licenses.py`, which also checks the libraries for iOS.
- Signing certificates, provisioning profiles and App Store Connect keys never go into the repository; `.gitignore` excludes them.
