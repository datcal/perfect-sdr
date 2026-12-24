# Perfect SDR

[![CI](https://github.com/datcal/perfect-sdr/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/datcal/perfect-sdr/actions/workflows/ci.yml)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue)](LICENSE)

A software-defined radio application for ham radio operators, written in Rust with [GPUI](https://gpui.rs).

**Status: the interface and a first receiver.** It receives with an RTL-SDR on USB or over the network, shows a live spectrum and
waterfall, and plays broadcast FM and narrow FM. It shows where satellites are and when they pass, and follows their Doppler
shift. All other screens (SSTV, logbook, QSL cards, transmit, memories, most settings) can be opened and used, but only show
sample data so far, and say so. Nothing is transmitted:
there is no code for it. Developed on Linux; iPad and iPhone are next.

![The Receive screen with two radios, each with its spectrum and waterfall](docs/receive.png)

*The Receive screen with two real RTL-SDR radios, one on the 2 m band and one on FM broadcast.*

## Download

Every [release](https://github.com/datcal/perfect-sdr/releases) has these downloads. Which one is for you:

| System | File ending |
|---|---|
| Windows (x86-64) | `windows-x86_64.zip` |
| Mac with an Apple chip (M1 or newer), macOS 14.2 or newer | `macos-aarch64.zip` |
| Debian, Ubuntu, Linux Mint, Raspberry Pi OS | `.deb` |
| Fedora | `.rpm` |
| Any Linux with Flatpak | `.flatpak` |
| Any other Linux, without installing | `.AppImage` |
| Linux, only the files | `.tar.gz` |

The Linux files exist for `x86_64` (usual PCs) and `aarch64` (64-bit ARM, such as a Raspberry Pi with a 64-bit system).
They need Ubuntu 22.04, Debian 12, Raspberry Pi OS 12 or anything newer, and a graphics driver with Vulkan. The Mac and Linux
files are started once automatically before a release, but only Linux on x86-64 was used with a radio so far.

### Linux

- `.deb`: `sudo apt install ./perfect-sdr-*.deb`. `.rpm`: `sudo dnf install ./perfect-sdr-*.rpm`.
- `.flatpak`: `flatpak install ./perfect-sdr-*.flatpak`. The first time it also loads a runtime from Flathub.
- `.AppImage`: allow it to run with `chmod +x perfect-sdr-*.AppImage`, then start it.
- `.tar.gz`: unpack it and start `bin/perfect-sdr`. To have it in the menu, copy it into your home folder with
  `cp -r bin share ~/.local/`.

For a stick on USB, install the package `rtl-sdr` of your distribution too: its udev rules give access to the stick.
The `.deb` and `.rpm` usually bring it along.

### Mac

Nobody has used the app on a real Mac yet, so please [report](https://github.com/datcal/perfect-sdr/issues) what you see.
It is not signed with an Apple developer account, so macOS blocks it the first time:

1. Unpack the download and move Perfect SDR into the Applications folder.
2. Open it. macOS says that it cannot check the app. Click Done, not Move to Trash.
3. Within an hour, open System Settings > Privacy & Security, scroll down to Security and click Open Anyway.
4. Confirm with your password. From then on it opens like any other app.

The steps are [from Apple](https://support.apple.com/guide/mac-help/mh40616/mac). A new version of Perfect SDR needs them again.
For a radio in your network, macOS also asks whether the app may find devices on the local network: allow it.

### Windows

Unpack it and start `perfect-sdr.exe`. It was not tried with a radio yet. Windows warns about it, because it is not signed.
A stick on USB needs the WinUSB driver, for example from [Zadig](https://zadig.akeo.ie).

## Run

Needs a current stable Rust, a C compiler and the development files of ALSA, fontconfig, Wayland, X11 and xkbcommon. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
```

From the source:

```bash
cargo run --release -p perfect-sdr -- usb
cargo run --release -p perfect-sdr -- radio.local:1234
```

`usb` is the first RTL-SDR stick that is plugged in. No other program may use it at the same time, also no `rtl_tcp`
on this computer. On Linux the udev rules of the rtl-sdr package give access to it. Tuners: R820T, R820T2, R860
(RTL-SDR v3; not tried on a real one yet) and FC0012 (cheap DVB-T sticks).

For a stick on another computer, the other end is `rtl_tcp` from the rtl-sdr package: `rtl_tcp -a 0.0.0.0`. It has no login, so use it only in a trusted network.
Without an address the app starts with sample radios that make up their signals. Radios in the Home tab lists the sticks
that are plugged in and takes addresses, which are remembered. `--mute` starts without sound.

### Satellites

Enter your grid locator, such as JO40 or JO40ab, in Settings, Station. The Satellites screen then shows the passes of the ISS,
SO-50, RS-44, AO-7, FO-29 and Meteor-M2 4 over your station, and where QO-100 stands in your sky. While a satellite is followed,
a receiver on one of its frequencies moves along with the Doppler shift.

The orbits come from [CelesTrak](https://celestrak.org), once a day while the app runs, or as chosen in Settings, Satellites. They are
kept in the settings folder, so everything also works without internet, for about two weeks well. Your location is not sent.

### Parts in windows of their own

Every part, for example a waterfall, the satellite map or the receivers, can be taken out of the main window: with the
small button in its head, or in the tab Windows. F11 or Full screen fills the monitor the window is on, Escape goes back.
Put back, or closing the window, returns the part to its screen. Windows are opened again at the next start.

### Themes

Receive > View > Theme changes the look of the whole app, and Signal display how the spectrum is drawn. Four themes come
with the app: Graphite, Night station, Space postcard, and Amber and walnut. A theme is a small text file, and you can make
your own while the app shows every change as soon as you save it: see [themes/README.md](themes/README.md).

### Control by Claude and other assistants (MCP)

Settings, Control, Control through MCP starts a [Model Context Protocol](https://modelcontextprotocol.io) server at
`http://127.0.0.1:7373/mcp`; `--mcp` does the same for one run and `--mcp=PORT` on another port. It is off by default.
In this folder Claude Code finds it by itself (`.mcp.json`), elsewhere:

```bash
claude mcp add --transport http perfect-sdr http://127.0.0.1:7373/mcp
```

An assistant can read the state, use radios, receivers, screens, switches and options, measure and record the sound of
each side, and take pictures of the window (Linux only so far). For everything else it can click and type in the window.
There is no password: any program on this computer can connect while it is on, but no other computer and no web page.
"Allow transmitting" can only be switched on by hand.

| Action | How |
|---|---|
| Tune | Click in the spectrum or waterfall |
| Step to the next channel | Mouse wheel over the spectrum, or the arrow keys |
| Enter a frequency | Type it in MHz, then Enter |
| Change one digit | Mouse wheel over the digit, or click its upper or lower half |
| Change the filter width | Drag an edge of the channel in the spectrum |
| Move along the band | Drag the strip below the waterfall; the radio follows |
| Make weak signals brighter or darker | Drag the color scale beside the waterfall |
| Make a box larger or smaller | Drag the border between two boxes; double-click it for the usual size |
| Divide spectrum and waterfall | Drag the frequency scale between them |
| Change the look | View tab: colors, 3D, speed, style, persistence, smoothing, resolution |
| More | Right mouse button in the spectrum |
| Next receiver, mute, stop, log a contact | Tab, M, Space, Ctrl+L |
| Explain a control | Settings, Help, Show info buttons |

## Structure

| Crate | Contents |
|---|---|
| `crates/dsp` | Filters, demodulators, spectrum. Pure computation |
| `crates/orbit` | Positions, passes and Doppler shift of satellites. Pure computation |
| `crates/source` | Receivers, behind the traits `SampleStream` and `Control`. `rtl_usb` for sticks on USB, `rtl_tcp` for the network |
| `crates/engine` | Connection, tuning, audio output and the threads. Everything an interface needs |
| `apps/desktop` | The desktop app: the GPUI interface and the settings file |
| `apps/ios` | The iPad and iPhone app, not started yet |

The radio receives 2.4 MHz at once if the network carries it (about 5 MB/s), else 1.92 or 0.96 MHz. Bandwidth in the ribbon
sets a fixed width.

One `Engine` is one radio. Several can run at the same time, each with its own receiver, and one `AudioOutput` plays them
together. The desktop app connects up to four, for example `perfect-sdr usb radio.local:1234`, and remembers
address, frequency, mode and volume of each. Of several receivers on one radio, only the selected one has sound.

The desktop app has one full screen per job: Receive, Satellites, SSTV, Logbook, Transmit. Each has its own ribbon, and
the radios keep playing when the screen changes. In `apps/desktop/src`, `station.rs` holds the state and what the controls
do. `screen.rs` draws the window and puts the screens together from `ribbon.rs`, `controls.rs`, `satellites.rs`,
`logbook.rs`, `panels.rs` and `dialogs.rs`, with the movable borders from `borders.rs`. `scope.rs` is the spectrum with its waterfall, `draw.rs` holds the drawing tools
and the world map, and `sample.rs` makes up signals. `orbit.rs` knows the satellites and
their passes, and `orbit_data.rs` loads and keeps their orbits. `windows.rs` gives parts their own
windows. `themes.rs` reads the themes in `themes`, and drawing code asks it for colors by what they are for. `mcp.rs` is the server for other programs and `commands.rs` what they can do; a test there checks that every
switch and option is known.

`crates` holds what all apps share and knows nothing about the interface. `apps` holds one folder per app.

Receive without an interface, into a WAV file:

```bash
cargo run --release -p perfect-sdr-engine --example record -- radio.local:1234 100.0 wfm 10 out.wav
```

## Test

```bash
cargo test --release --workspace
```

The tests need no receiver: a small server in the test plays the part of `rtl_tcp`.

After adding or updating a library, check that its license fits:

```bash
python3 scripts/check_licenses.py
```

## Known limits

- Mono only, no RDS.
- 24 to 1766 MHz; the direct sampling mode for shortwave is not used yet.
- AM, USB, LSB and CW can be chosen, but have no sound yet. Filter width, AGC, noise controls and recording do nothing yet.
- Levels of a real radio are relative to its full scale (dB, not dBm), and the S-meter is not calibrated.
- Only the seven satellites named above. Their frequencies are part of the app and can be out of date.
- QO-100 sends on 10 GHz. There is no setting for a converter (LNB) yet, so its frequencies cannot be tuned to.
- Passes are not recorded, and there are no reminders.
- The audio spectrum is only drawn for sample radios.
- The band plan is a rough one for Europe (IARU region 1). It does not say what you are allowed to use.
- Contacts, memories and most settings, the location too, are forgotten when the app closes. The look of the waterfall and the sizes of the
  boxes are kept.
- On some networks a connection can be slow for as long as it lasts. The app notices within a second and connects again,
  up to five times in a row; if that does not help it says how much of the signal arrives.

## Contributing

Bug reports, tests with real radios and code are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). Please report security problems
privately, see [SECURITY.md](SECURITY.md).

## License

[Mozilla Public License 2.0](LICENSE). Changes to these files stay open, and the app can be offered in the App Store.

The fonts are in `apps/desktop/assets/fonts`, each with its license beside it: Roboto under the Apache License 2.0; Saira,
Saira Condensed, Work Sans and Bowlby One under the SIL Open Font License 1.1.
The world map `apps/desktop/assets/land.txt` comes from [Natural Earth](https://www.naturalearthdata.com) (public domain)
through world-atlas, see `land.LICENSE.txt` beside it.

`vendor` has changed copies of two parts of GPUI, Apache License 2.0; `CHANGES.md` in each folder says what and why.

Libraries that are only available under the GPL, LGPL or AGPL are not used, because their terms conflict with those of the
App Store. This includes `librtlsdr`, so `crates/source/src/rtl_usb` is a driver of its own on top of `nusb` (MIT or Apache-2.0).
The files `chip.rs` and `r82xx.rs` are adapted from [rtlsdr-nusb](https://github.com/bastibl/rtlsdr-nusb), which is based
on [webrtlsdr](https://github.com/jtarrio/webrtlsdr) and Google's Radio Receiver, and stay under the
[Apache License 2.0](LICENSES/Apache-2.0.txt). `fc0012.rs` was written for this project. Drivers with a permissive license
whose own text says that they are ported from or match `librtlsdr` were not used.
