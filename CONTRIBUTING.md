# Contributing

Thank you for helping. Bug reports from real radios are as useful as code.

## Before you start

- For a bug or a small fix, open an issue or a pull request directly.
- For a new feature, a new radio or a new library, open an issue first, so that nobody writes something that does not fit.
- Everything in the repository is in English.

## Build and test

You need a current stable Rust from [rustup](https://rustup.rs), a C compiler and a few system libraries. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
```

CI runs these five checks on Linux. The tests need no radio.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked
python3 scripts/check_licenses.py
python3 scripts/check_release.py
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

## Commit messages

Commits follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), because the version number and the
changelog are made from them:

```text
fix(source): find sticks without a serial number

An optional text after an empty line says why.
```

| Start | For | Next version, before 1.0 |
|---|---|---|
| `feat:` | Something new for the person using the app | 0.1.0 to 0.2.0 |
| `fix:` | A repaired fault | 0.1.0 to 0.1.1 |
| `perf:`, `revert:` | Faster than before; an earlier change taken back | 0.1.0 to 0.1.1 |
| Any type with `!`, such as `feat!:`, or a `BREAKING CHANGE:` line at the end | Something that worked before works differently or is gone | 0.1.0 to 0.2.0 |
| `docs:`, `test:`, `refactor:`, `style:`, `build:`, `ci:`, `chore:` | Everything else | No new version |

The part in brackets is optional and names the area, such as `source`, `engine`, `dsp` or `desktop`.

A check on every pull request looks at its title and all its commits. It has to pass before a merge. Merge commits, such as
`Merge branch 'main' into my-branch`, are exempt. To notice mistakes earlier, let git check each message on your computer:

```bash
git config core.hooksPath .githooks
```

To correct messages that are already in your pull request, use `git rebase -i main` and choose `reword`, then push with
`--force-with-lease`.

## Pull requests

- One subject per pull request, with a short description of what changes and why.
- Say how you tested it, and with which radio.
- Commits have to be [signed](https://docs.github.com/en/authentication/managing-commit-signature-verification/signing-commits).
- CI has to be green. Only the maintainer merges.

## Releases

A bot keeps one pull request open with the next version number and the changelog. When the maintainer merges it, the
version gets its tag, and GitHub builds the downloads and publishes the release. Nobody edits version numbers by hand.
Only the app has a version: leave it out in the `Cargo.toml` of a new crate, like in the others in `crates`.

Pull requests are tested on Linux. Windows and macOS are tested for each new version, and it is only published if all tests
pass. The iPhone and iPad app follows after that, see [apps/ios/README.md](apps/ios/README.md#for-the-app-store).

Please follow the [code of conduct](CODE_OF_CONDUCT.md), and report security problems as described in [SECURITY.md](SECURITY.md).
