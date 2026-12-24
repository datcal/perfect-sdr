# Contributing

Thank you for helping. Bug reports from real radios are as useful as code, especially from hardware the README calls untested.

## Before you start

- For a bug or a small fix, open an issue or a pull request directly.
- For a new feature, a new radio or a new library, open an issue first, so that nobody writes something that does not fit.
- Everything in the repository is in English.

## Build and test

You need a current stable Rust from [rustup](https://rustup.rs), a C compiler and a few system libraries. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
```

CI runs these four checks. The tests need no radio.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
python3 scripts/check_licenses.py
```

Clippy warnings do not fail CI, but please do not add new ones.

Without an address the app starts with sample radios, which is enough for most work on the interface:

```bash
cargo run --release -p perfect-sdr -- --mute
```

## Where things go

The README describes the [structure](README.md#structure). In short: `crates` holds what all apps share and knows nothing
about the interface, `apps` holds one folder per app. Signal processing in `crates/dsp` does no input or output and has tests.

A screen that shows made-up data has to say so, and the README must not promise more than works.

## Licenses

The project is under the [Mozilla Public License 2.0](LICENSE). By contributing you agree that your work is published under it,
and you confirm that you may do that. New source files start with `// SPDX-License-Identifier: MPL-2.0`.

- **No GPL, LGPL or AGPL.** Their terms conflict with those of the App Store. This covers libraries, copied code and code
  ported from such projects, which includes `librtlsdr`. If you learned how a chip works from GPL code, say so in the pull request.
- Code from projects with a permissive license is fine if the file keeps its license and names its source.

## Pull requests

- One subject per pull request, with a short description of what changes and why.
- Say how you tested it, and with which radio.
- Commits have to be [signed](https://docs.github.com/en/authentication/managing-commit-signature-verification/signing-commits).
- CI has to be green, and the maintainer reviews and merges.

Please follow the [code of conduct](CODE_OF_CONDUCT.md), and report security problems as described in [SECURITY.md](SECURITY.md).
