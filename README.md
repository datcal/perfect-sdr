# Perfect SDR

[![CI](https://github.com/perfect-sdr/perfect-sdr/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/perfect-sdr/perfect-sdr/actions/workflows/ci.yml)
[![License: MPL-2.0](https://img.shields.io/badge/license-MPL--2.0-blue)](LICENSE)

A software-defined radio application for ham radio operators, written in Rust with [GPUI](https://gpui.rs).

It receives with RTL-SDR sticks on USB or over the network, up to four at once, with a live spectrum and waterfall for each, and
plays FM, AM, SSB and Morse code (CW). It records the sound and the raw signal, and can go back a minute to play a signal you
missed. It shows where satellites are and when they pass, and follows their Doppler shift. It decodes SSTV pictures, scans whole
bands, shows the shortwave conditions, and keeps a logbook with QSL cards, memories and your settings.

It runs on Linux, macOS, Windows and Android, and on the iPad and the iPhone if you build it yourself. **It cannot send on the air**: the
Transmit part of the Listen screen makes the signal you would send and records it, so that you can hear how you sound.

## Screens

The signals, callsigns and contacts in these pictures are made up; `--samples` shows the same signals without a radio.

### Desktop

One screen for each job in the menu at the left, and up to four radios at once, each with its own spectrum and waterfall. Every
part can also have a window of its own.

![Listen on the desktop: the receiver, the waterfalls of two radios, and the log with the transmitter below it](docs/screens/desktop-receive.png)

| Satellites | Logbook | SSTV |
|---|---|---|
| ![Satellites beside the map with the ISS, where to look and what to listen to](docs/screens/desktop-satellites.png) | ![List of contacts with a QSL card and a map](docs/screens/desktop-logbook.png) | ![A picture that is being received beside the waterfall](docs/screens/desktop-sstv.png) |

### iPad

The menu with all screens is at the left, and the values below the waterfall are also the buttons. It works in landscape and
upright.

![Listen on the iPad with two radios](docs/screens/ipad-listen.png)

| Satellites | Logbook | Propagation | Upright |
|---|---|---|---|
| <img src="docs/screens/ipad-satellites.png" alt="Passes of satellites beside the map with the ISS" width="230"> | <img src="docs/screens/ipad-logbook.png" alt="List of contacts with a QSL card and a map" width="230"> | <img src="docs/screens/ipad-propagation.png" alt="Which shortwave bands are open, with a map" width="230"> | <img src="docs/screens/ipad-listen-upright.png" alt="Listen on an iPad held upright" width="130"> |

### iPhone

Five places in the bar at the bottom, and the settings of a signal open over the lower half of the picture, within reach of the
thumb.

| Listen | Change a setting | Satellites | Logbook |
|---|---|---|---|
| <img src="docs/screens/iphone-listen.png" alt="Listen on the iPhone" width="200"> | <img src="docs/screens/iphone-setting.png" alt="The filter, opened from below" width="200"> | <img src="docs/screens/iphone-satellites.png" alt="Map with the ISS" width="200"> | <img src="docs/screens/iphone-logbook.png" alt="List of contacts" width="200"> |

### Android

On a phone the app looks as on the iPhone, on a tablet as on the iPad.

![Listen on an Android tablet](docs/screens/android-tablet.png)

| Listen | Satellites | Logbook |
|---|---|---|
| <img src="docs/screens/android-listen.png" alt="Listen on an Android phone" width="200"> | <img src="docs/screens/android-satellites.png" alt="Next passes of satellites on an Android phone" width="200"> | <img src="docs/screens/android-logbook.png" alt="List of contacts on an Android phone" width="200"> |

## Download

Every [release](https://github.com/perfect-sdr/perfect-sdr/releases) has these downloads. Which one is for you:

| System | File ending |
|---|---|
| Windows (x86-64) | `windows-x86_64.zip` |
| Mac with an Apple chip (M1 or newer), macOS 14.2 or newer | `macos-aarch64.zip` |
| Debian, Ubuntu, Linux Mint, Raspberry Pi OS | `.deb` |
| Fedora | `.rpm` |
| Any Linux with Flatpak | `.flatpak` |
| Android 8 or newer, an early version | `android.apk` |
| Any other Linux, without installing | `.AppImage` |
| Linux, only the files | `.tar.gz` |

The Linux files exist for `x86_64` (usual PCs) and `aarch64` (64-bit ARM, such as a Raspberry Pi with a 64-bit system).
They need Ubuntu 22.04, Debian 12, Raspberry Pi OS 12 or anything newer, and a graphics driver with Vulkan.

### Linux

- `.deb`: `sudo apt install ./perfect-sdr-*.deb`. `.rpm`: `sudo dnf install ./perfect-sdr-*.rpm`.
- `.flatpak`: `flatpak install ./perfect-sdr-*.flatpak`. The first time it also loads a runtime from Flathub.
- `.AppImage`: allow it to run with `chmod +x perfect-sdr-*.AppImage`, then start it.
- `.tar.gz`: unpack it and start `bin/perfect-sdr`. To have it in the menu, copy it into your home folder with
  `cp -r bin share ~/.local/`.

For a stick on USB, install the package `rtl-sdr` of your distribution too: its udev rules give access to the stick.
The `.deb` and `.rpm` usually bring it along.

### Mac

The app is not signed with an Apple developer account, so macOS blocks it the first time:

1. Unpack the download and move Perfect SDR into the Applications folder.
2. Open it. macOS says that it cannot check the app. Click Done, not Move to Trash.
3. Within an hour, open System Settings > Privacy & Security, scroll down to Security and click Open Anyway.
4. Confirm with your password. From then on it opens like any other app.

The steps are [from Apple](https://support.apple.com/guide/mac-help/mh40616/mac). They are needed once: updates from inside the
app do not ask again, only a new version loaded with the browser does.
For a radio in your network, macOS also asks whether the app may find devices on the local network: allow it.

### Windows

Unpack it and start `perfect-sdr.exe`. Windows warns about it, because it is not signed.
A stick on USB needs the WinUSB driver, for example from [Zadig](https://zadig.akeo.ie).

### iPad and iPhone

There is no download for them yet. With a Mac, Xcode and [Rust](https://rustup.rs) you can build the app and install it on
your own iPad or iPhone with iPadOS or iOS 17 or newer. The first lines of [apps/ios/build.sh](apps/ios/build.sh) say how. With a free Apple
account the app runs for 7 days, then it has to be installed again.

Swipe over the waterfall to move along the band, zoom with two fingers, tap a signal to listen to it, and rest the finger for
the menu. Recordings and pictures are in the Files app, under On My iPad or On My iPhone, Perfect SDR. The radio has to be in the network: on
USB is not possible, and neither are parts in windows of their own.

An iPad has a menu with all screens at the left, and works in landscape and upright. While you listen, the values below the
waterfall are also the buttons: tap one, such as Mode or Squelch, and its settings open above it. Beside each other with
another app the iPad shows the layout of the phone.

A phone has five places in the bar at the bottom: Listen, Satellites, Logbook, Tools and Settings. While you listen, everything
opens over the lower half of the picture: tap the name of the radio for radios and receivers, the star for saved frequencies, the
frequency to type another one, and Mode, Filter, Squelch, Gain or the step to change them. Scan, SSTV, propagation, rewind,
recordings, QSL cards and the test transmitter are under Tools.

### Android

The `.apk` is an early version for phones and tablets with Android 8 or newer and a 64-bit ARM chip. Open the download on the
device and allow once that your browser may install apps. It has the layouts of the iPhone and the iPad. The radio has to be in
the network. Install a newer `.apk` over the old one, your settings stay.

### Updates

The app asks GitHub shortly after the start and every six hours whether there is a newer version, and then shows a button at the
top. One click loads it, a second one restarts the app. The new version takes the place of the old one, which is
removed; settings, contacts and memories stay. The file or folder keeps its name, even if that has the old number in it.
Settings, About shows how it goes, and has the switch Look for new versions. The question says nothing about you.

| Installed from | Update |
|---|---|
| `macos-aarch64.zip`, `windows-x86_64.zip`, `.AppImage`, `.tar.gz` | In the app |
| `.deb`, `.rpm`, `.flatpak` | The app says that there is a new version and opens the page to load it |
| The source | `git pull` and build again |

Before the old version is replaced, the download is compared with the checksum GitHub gives for it, and the new version is
started once to see that it runs on this computer. The downloads have no signature of their own: whoever controls the
GitHub project controls the updates.

## Run

Needs a current stable Rust, a C compiler and the development files of ALSA, fontconfig, Wayland, X11 and xkbcommon. On Ubuntu 24.04:

```bash
sudo apt-get install build-essential pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
```

From the source:

```bash
cargo run --release -p perfect-sdr -- usb
cargo run --release -p perfect-sdr -- radio.local:1234
cargo run --release -p perfect-sdr -- sdr://radio.local:5555
```

`usb` is the first RTL-SDR stick that is plugged in. No other program may use it at the same time, also no `rtl_tcp`
on this computer. On Linux the udev rules of the rtl-sdr package give access to it. Tuners: R820T, R820T2, R860
(RTL-SDR v3) and FC0012 (cheap DVB-T sticks).

For a stick on another computer, the other end is `rtl_tcp` from the rtl-sdr package: `rtl_tcp -a 0.0.0.0`. It has no login, so use it only in a trusted network.

`sdr://host:port` is a radio behind a SpyServer, which many people share on the internet; without a port it is 5555. Public radios, beside
Add radio, lists those that are [public](https://airspy.com/directory/), with their range, place and free places. Some owners fix the
band or the time one may listen, and some radios in the list do not answer. WebSDR, KiwiSDR and OpenWebRX are web pages for a
browser and cannot be added.

A click on the selected receiver at the top opens the list of radios, and Add radio there shows the sticks that are plugged in and takes addresses. Without an address on the command line the app
connects to the radios that were connected when it was closed, with the same receivers and settings. `--samples` adds radios
that make up their signals, to look around without a radio. `--mute` starts without sound.

### Shortwave

An RTL-SDR v3 receives from 500 kHz on, on USB and through `rtl_tcp`. Below 24 MHz the app switches the stick to direct sampling
(Q branch) by itself, and back above. Things to know:

- It needs a stick made for this, such as the RTL-SDR v3, and an antenna for shortwave. Other sticks with the same tuner cannot be
  told apart: they can be tuned there too, but receive nothing.
- The tuner is bypassed, so RF gain has only two states: Auto lets the chip lift weak signals, anything else does not.
- The stick mirrors its range at 14.4 MHz. A strong station on 9.6 MHz can also appear on 19.2 MHz (28.8 minus 9.6), and the
  other way around. A filter in front of the stick helps.

### Scan

The Scan screen goes through more frequencies than a radio receives at once: a whole band, such as 430 to 440 MHz, or your
memories. It looks at all channels of 2 MHz at the same time and then moves on, so the 2 m band takes less than half a second a
round and 70 cm about two seconds.

- **Whole band** puts the parts together into one spectrum and one waterfall, in which each line is a round. Click in it to listen
  there, turn the mouse wheel to zoom and drag to move.
- A new band is first gone through once without a stop. After that, **when something is heard** the scan can only list
  it, listen until it ends or for a few seconds, or stay there. Go on leaves a signal, and Skip never stops there again.
- If you stop the scan on a signal, the receiver stays there. Otherwise it goes back to where it was, also after closing the app.
- **Found signals** says when and how often each was heard. Press a line to listen to it, or save it as a memory.

There is no sound while it searches, short signals between two rounds are missed, and a line exactly in the middle of a part is
left out, because radios make one there themselves. On a slow network choose the Scan speed Thorough, or signals can appear
in the wrong place. The step counts from the first frequency. Listening to some services is not allowed in every country.

### Satellites

Enter your grid locator, such as JO40 or JO40ab, in Settings, Callsign and place. The Satellites screen then shows the passes of the ISS,
SO-50, RS-44, AO-7, FO-29 and Meteor-M2 4 over your station, and where QO-100 stands in your sky. While a satellite is followed,
a receiver on one of its frequencies moves along with the Doppler shift. **All satellites**
lists every one that sends something, about 1,300, to search by name or number and to narrow down to those one can send to, SSTV,
weather or fixed ones. The star makes one a favorite, and the favorites are in front. **Orbit data** switches whole groups, such as
the CubeSats AO-73, AO-91, JO-97 and SONATE-2.

**Listen** at a signal opens a page made for it: pictures for SSTV, the frequency to send on, a microphone test and the log for
repeaters and transponders, recording for the rest. The button at the upper left leads back, and the
radio to what it received before, unless it is recording. This is on computers; an iPad and an
iPhone have the satellites that came with the app and the favorites synced from a computer.

Tick a pass in the list and it is recorded by itself, from rise to set; **Record every pass** under Recording does that for all of them.
The receiver of the Satellites screen is tuned to the satellite and goes back afterwards. **Record as** chooses sound, spectrum or
both. The app and your desktop remind you before the satellite you follow rises, and before a pass that will be recorded.

The orbits come from [CelesTrak](https://celestrak.org), once a day while the app runs, or as chosen in Settings, Satellites. When
it does not answer, they come from [SatNOGS DB](https://db.satnogs.org) (CC BY-SA 4.0), as do the names and frequencies of all satellites. They are
kept in the settings folder, so everything also works without internet, for about two weeks well. Your location is not sent.

### QO-100

QO-100 sends on 10489.5 to 10490 MHz, which a converter (LNB) at the dish brings down to the reach of the radio. Enter its
frequency in Settings, Satellites, usually 9750 MHz. Then choose QO-100 on the Satellites screen. As this satellite stands still,
the map and the passes make room for its transponder, with the frequencies it really sends on. **Go to** tunes to a part of the band
plan with the mode that belongs there; a click or typing a frequency such as 10489.7 works too.

- **Beacon lock** finds the beacon in the middle of the transponder, measures how far converter and radio have drifted, and
  moves the receiver along. It needs about two seconds and finds the beacon up to 800 kHz beside its place.
- **Signal here** compares the station you hear with the beacon. Nobody may be stronger than that, which is also what the dashed
  line in the spectrum shows.
- **Dish** tells where to point it from your grid locator, and how far to turn the LNB. **Aim by sound** plays a tone that rises as
  the beacon gets stronger, so you can turn the dish without looking at the screen.
- **Send** shows the send frequency for your own transmitter and whether the
  [band plan](https://amsat-dl.org/en/p4-a-nb-transponder-bandplan-and-operating-guidelines) allows your mode there. Speak a test
  records your signal, as in the Transmit part of the Listen screen. The app cannot send on the air.
- **LEILA** is a guard on the ground that puts a siren on stations that are too strong. The app recognizes the siren
  on the station you hear and says so.

To try it without a dish, let the computer make up the satellite and connect the app to `127.0.0.1:1234`:

```bash
cargo run --release -p perfect-sdr-engine --example qo100
```

### Shortwave conditions

The Propagation screen helps to tell whether a silent shortwave radio is to blame, or the ionosphere. With your grid locator from
Settings, Callsign and place it shows how far each band reached around you in the last hour, the state of the closest amateur band for the
broadcast bands, the sun and the magnetic field, and which of the 18 beacons of the NCDXF and the IARU sends right now. The beacons
work without internet; those on 24.930 and 28.200 MHz can be heard with any RTL-SDR, the other three with one made for shortwave.

Reception reports of [WSPR](https://en.wikipedia.org/wiki/WSPR_(amateur_radio_software)) come from [wspr.live](https://wspr.live), space weather
from [NOAA](https://www.swpc.noaa.gov), every half hour while the screen is open, or only with Refresh, as chosen in Settings, Propagation.
Your location is not sent: everybody asks for the whole world, and the app picks out what is around you. Good, fair and poor
are our own estimate from how many parts of the world were reached. **wspr.live does not allow commercial use**, so
whoever sells an app made from this one needs another source.

### Transceiver

The app can read and set the frequency and the mode of the radio beside your computer, and show its signal meter. It is under
More on the Listen screen, and is set up in Settings, Transceiver. **It cannot make the radio transmit.**

- **Icom, Kenwood, Yaesu and several hundred others** on a USB or serial cable, through [Hamlib](https://hamlib.github.io). Install it
  (on Ubuntu the package `libhamlib-utils`), look up the number of your radio with `rigctl -l`, and start its server, for example for an
  IC-7300: `rigctld -m 3073 -r /dev/ttyUSB0`. Leave the address empty if it runs on the same computer. rigctld has no login, so use it
  only in a trusted network.
- **Icom radios with a network port**, such as IC-705, IC-7610, IC-9700 and IC-905, without another program. Switch on network
  control in the menu of the radio and set up a user there. The radio serves one program at a time.

Follow transceiver keeps the radio and the selected receiver together: turn the knob and the app goes along, click in the spectrum
and the radio does, or both. Connecting never changes what the radio is tuned to. With a satellite, the radio gets the
frequency with the Doppler shift.

### Parts in windows of their own

Every part, for example a waterfall, the satellite map or the receivers, can be taken out of the main window: with the
small button in its corner, or on the Listen screen under View, Layouts and own windows. F11 or Full screen fills the monitor the window is on, Escape goes back.
Put back, or closing the window, returns the part to its screen. Windows are opened again at the next start.

### Layouts and pictures of the window

**Save or delete a layout** under View, Layouts and own windows, keeps how the window is arranged under a name: panels, sizes, the placing of the radios and
the parts in windows of their own. Each saved layout then has a button there. **Screenshot** under More on the Listen screen saves a picture of the
window in `Perfect SDR` in your pictures folder; only on Linux.

### Logbook, memories and QSL cards

Type a callsign in the Logbook screen and press Enter: date, time, frequency and mode are filled in, and the contact is on
the disk before the fields are empty again. Without a radio, frequency and mode are typed beside them. Import and Export exchange contacts with other logbooks as ADIF files (`.adi`);
fields that the app does not show are kept, and contacts that are there already are left out. Contacts through a satellite
are saved with the frequency you heard, since the app does not know the one you sent on.

A QSL card is saved as a PNG picture of 1680 by 1080 dots in `Perfect SDR` in your pictures folder; backups of the logbook
go to `Perfect SDR` in your documents folder. Everything else is in the folder for settings of your system, on Linux
`~/.config/perfect-sdr`. How contacts are written there, and why nothing is lost when the power fails, is in
[docs/storage.md](docs/storage.md).

Five card designs come with the app: Letterpress, Great circle map, Photo, Morse and Satellite. **Edit card** opens an editor in
which you move and change everything on them, add texts, pictures and details of the contact, and keep your own designs. A design is an open
text file: see [cards/README.md](cards/README.md).

**QSL cards** in the menu (on a phone under Tools) shows which contacts still need a card, and which cards are sent or received. Tick
contacts there, or take all that wait: **Save** makes pictures, **Print** puts them into a PDF file, four in real size (14 by 9 cm) on an A4
page, and opens it with your PDF program, and **Mark sent** notes that they went out.

### Sync between devices

Settings > Sync brings the logbook, the memories, your station and the look of the app to the same state on all your devices:
through a folder they share (iCloud Drive on macOS and Windows, Dropbox, Syncthing and others), through a server of your own
with WebDAV, or through Google Drive in builds that are registered at Google. It is off at first, every device keeps a full
copy, and nothing is lost without a connection. What is copied and how: [docs/sync.md](docs/sync.md).

### When something goes wrong

The app writes errors, warnings and crashes into a file that is still there after it was closed: Settings, Error log, Open the
log. Passwords, your callsign, your place and the names of your computers are left out. If you want to help, switch on Send error
reports there: the developer then gets errors and crashes, without anything that says who you are. That is off by default, and
Show reports has every word of them. More in [docs/errors.md](docs/errors.md).

The app collects no data about you. What it stores and what it loads: [docs/privacy.md](docs/privacy.md).

### Sound and recordings

- **Modes**: WFM, NFM, AM, USB, LSB and CW. For USB and LSB the frequency is that of the suppressed carrier. In CW a signal on the
  frequency is heard as a tone of 700 Hz. Steps of 0.1 and 1 kHz, under Step beside the frequency, help to tune them.
- **Filter**: drag the slider, or the edges of the channel in the spectrum.
- **AGC**: makes weak and strong signals equally loud in AM, SSB and CW. Off is a fixed gain of 40 dB, limited so that strong signals do
  not get louder than with the others.
- **Noise reduction** lowers steady hiss, the **noise blanker** cuts out clicks, and the **notch** removes whistles: up to four steady
  ones by itself, or the tone chosen with its slider. They apply to all radios.
- **Rewind**: the app keeps the last minute of everything the radio receives. Click a signal in the waterfall with the right mouse button
  and choose Listen from here to hear what you missed, or go back with Go back 10 s, the left arrow key, or by dragging the seconds
  beside the waterfall. Any frequency and mode in the band can be tuned in the past too. SSTV and running recordings stay in the
  present. Another band, End or Live ends it. The past is only in memory, up to 290 MB per minute and radio; Settings,
  Recording changes how much is kept, or switches it off.
- **Recordings begin earlier**: a recording contains the 5 seconds before the button was pressed (Settings, Recording: 3 to 10 seconds, or
  off). If you listen to the past, it begins at what you hear instead. The raw signal goes back at most to where the radio moved
  to this part of the band.
- **Play back**: The Recordings screen lists your recordings. Sound is just played. A recording of the spectrum becomes a radio
  of its own, whose receiver you can tune inside the recorded band, with any mode and filter. Recordings of other programs work
  too if their name has the frequency, such as `145800000Hz`, and their sample rate is a multiple of 240,000.
- **Without a radio**: Try sample signals on the start page plays four signals that the app makes itself.
- **Calibrate**: sticks are often a little off frequency. Tune to a signal whose frequency you know, type it in Settings, Radios and correction
  and press Calibrate, or enter the correction in ppm. Each radio has its own.
- **Sound**: Settings, Sound chooses the speaker, with a test sound, the level of both sides, a main volume, filters against hum
  and hiss, the same sound in both ears, left and right swapped, and how much sound is kept in reserve against gaps. If the
  chosen speaker is unplugged, the system default plays until it is back.
- **Recording**: Audio records the sound of the selected radio as FLAC or WAV, no matter how loud it is played. Spectrum records
  everything the radio receives as a WAV file with I and Q, about 10 MB per second at 2.4 MHz; when the radio moves to another
  part of the band, a new file begins. The files are in `Perfect SDR` in the music folder, which can be changed in Settings,
  Recording. Above 4 GB they are RF64 files, which not every program reads.
- **Plan a recording** on the Recordings screen records at a time you choose, once, every day or every week: enter date and start in UTC, how
  long, the frequency and the mode, and press Add. The app has to run then, with a radio. The receiver of the Receive screen is
  tuned for it and goes back afterwards.

### Measuring and identifying signals

Measure, under More on the Listen screen, turns the mouse into a measuring tool: drag a box over a signal in the spectrum or the waterfall. A
card beside it shows the middle, width, duration and height of the box, and how wide and how strong the signal in it is. The
edges can be dragged, a click still tunes, and Escape takes the box away. In the waterfall the box moves along with the signal.

"What is this signal?" on the card or in the right mouse button menu, or under More for the receiver's frequency, listens for
about three seconds and guesses the kind of signal:

- Bare carrier, Morse code, AM, USB, LSB, narrow FM, FM broadcast, packet radio, SSTV, on-off keyed data, data with 2 or 4
  frequencies, data with 2 or 4 phases, or something that looks like noise. For data it also measures the changes per second and
  names a well-known use, if there is one with these values.
- "Fits well", "Possible" and "Unsure" say how well the signal fits. It is a guess, not a proof: many systems look alike.
- It only looks at the shape of the signal. Nothing is decoded, and no content is shown.
- It listens to the present. A box can also measure the past of a rewound waterfall, but not identify it.
- If the app has a mode for it, "Listen in" tunes to the signal with that mode.

### SSTV pictures

Tune to a station that sends pictures, for example the ISS on 145.800 MHz in NFM. The SSTV screen draws each picture while it
arrives, and saves it when it ends as a PNG file in `Perfect SDR/SSTV` in your pictures folder. This also works while another
screen is open, on every connected radio, in NFM, AM, USB and LSB. SSTV has a receiver of its own, so you can listen to something
else meanwhile, also on the same radio while both are in the band it receives. Volume, squelch, notch and noise reduction do not affect
the picture.

- **Recognized by themselves**: Robot 36 and 72, Martin 1 and 2, Scottie 1, 2 and DX, PD50 to PD290, Pasokon P3, P5 and P7,
  Wraase SC2-120 and SC2-180.
- **Beginning missed**: the app usually finds out the mode from the lines after a few seconds, and draws from the first line it
  heard. If the signal is too weak for that, choose the mode by hand under Picture mode.
- **Corrected by themselves**: slant, a receiver that is up to 200 Hz off the frequency, and gaps when the network loses samples.

To decode a WAV recording of the app, without the app:

```bash
cargo run --release -p perfect-sdr-dsp --example sstv -- recording.wav
```

### Themes

Receive > View > Theme changes the look of the whole app, and Signal display how the spectrum is drawn. Four themes come
with the app: Graphite, Night station, Space postcard, and Amber and walnut. A theme is a small text file, and you can make
your own while the app shows every change as soon as you save it: see [themes/README.md](themes/README.md).

### Control by Claude and other assistants (MCP)

Settings, Control by other programs, Control through MCP starts a [Model Context Protocol](https://modelcontextprotocol.io) server at
`http://127.0.0.1:7373/mcp`; `--mcp` does the same for one run and `--mcp=PORT` on another port. It is off by default.
In this folder Claude Code finds it by itself (`.mcp.json`), elsewhere:

```bash
claude mcp add --transport http perfect-sdr http://127.0.0.1:7373/mcp
```

An assistant can read the state, update the app, scan bands, use radios, receivers, screens, switches and options, search and change the logbook and the memories, find and run every function that Ctrl+K knows, look at SSTV pictures, measure and record the sound of
each side, measure and identify signals, and take pictures of the window (only on Linux). For everything else it can click and type in the window.
There is no password: any program on this computer can connect while it is on, but no other computer and no web page.
The microphone can only be switched on by hand, in the app.

| Action | How |
|---|---|
| Find any function, setting, band or memory | Ctrl+K (Cmd+K on a Mac), then type a part of its name. Also takes a frequency, or a value such as `volume 40` |
| Menu bar on a Mac | Everything common is also in the menus at the top of the screen, with the usual keys such as Cmd+, for the settings and Cmd+1 to Cmd+7 for the screens |
| Tune | Click in the spectrum or waterfall. The bright strip under the mouse shows how much would be heard |
| Step to the next channel | Mouse wheel over the spectrum, or the arrow keys |
| Listen to a signal you missed | Right mouse button on it in the waterfall, Listen from here |
| Go back and ahead in time | Left and right arrow keys, or drag the seconds beside the waterfall; Shift and the mouse wheel; End for the present |
| Enter a frequency | Type it in MHz, then Enter |
| Change one digit | Mouse wheel over the digit, or click its upper or lower half |
| Change the filter width | Drag an edge of the channel in the spectrum |
| Move along the band | Switch on Navigator under View and drag the strip below the waterfall. The receiver keeps its frequency; further away than the radio receives at once it is silent, and a button leads back |
| Make weak signals brighter or darker | Floor and Contrast under View, or switch on Level scale there and drag the scale beside the waterfall |
| Make a box larger or smaller | Drag the border between two boxes; double-click it for the usual size |
| Divide spectrum and waterfall | Drag the frequency scale between them |
| Change the look | View on the Listen screen: colors, speed, style, persistence; Settings, Appearance: theme, 3D, smoothing, resolution |
| Change the QSL card | QSL cards, Edit card; then drag what is on the card, pull its corner, or press the arrows. Ctrl+Z takes a step back |
| Measure a signal | More, Measure, then drag a box over it |
| Find out what a signal is | Right mouse button on it, What is this signal? |
| More | Right mouse button in the spectrum |
| Next receiver, mute, stop, log a contact | Tab, M, Space, Ctrl+L |
| Make room for the waterfall | Receiver, Log and Transmit at the upper right of the Listen screen open and close the parts beside it |
| Record how you would sound | Ctrl+Enter (Cmd+Enter on a Mac) on the Listen screen, also while you type a contact. Again or Escape stops |
| Explain a control | Settings, Help, Show info buttons |
| See the version | Settings, About, or `perfect-sdr --version` |
| Update the app | The button in the menu when there is a new version, or Settings, About |

## Structure

| Crate | Contents |
|---|---|
| `crates/dsp` | Filters, demodulators, modulators, Morse code, gain control, noise reduction, spectrum, SSTV decoder, kinds of signals, beacon and siren of QO-100. Pure computation |
| `crates/orbit` | Positions, passes and Doppler shift of satellites. Pure computation |
| `crates/propagation` | Shortwave conditions: beacons, reception reports, sun and magnetic field. Pure computation |
| `crates/source` | Receivers, behind the traits `SampleStream` and `Control`. `rtl_usb` for sticks on USB, `rtl_tcp` and `spyserver` for the network |
| `crates/engine` | Connection, tuning, scanning, audio output, the microphone, recordings, test transmissions and the threads. Everything an interface needs |
| `crates/rig` | Frequency and mode of a transceiver, through rigctld or the network port of an Icom. Cannot transmit |
| `crates/logbook` | Contacts, how they are kept on the disk, and ADIF files |
| `crates/sync` | Copies those files between devices: a shared folder, WebDAV, Google Drive |
| `apps/desktop` | The app for computers, the iPad and the iPhone: the GPUI interface and the settings file |
| `crates/android` | The part of GPUI for Android: window, touches, keys, clipboard |
| `apps/ios` | What only the iPad and the iPhone need: how the app is built, signed and installed there |
| `apps/android` | How the app is built for Android phones and tablets, an early version |

The radio receives 2.4 MHz at once if the network carries it (about 5 MB/s), else 1.92 or 0.96 MHz. When the connection was
good for half a minute it tries more again, and less often each time that fails. Bandwidth under the three dots of a
radio sets a fixed width.

One `Engine` is one radio. Several can run at the same time, each with its own receiver, and one `AudioOutput` plays them
together. The desktop app connects up to four, for example `perfect-sdr usb radio.local:1234`, and remembers
address, frequency, mode and volume of each. Of several receivers on one radio, only the one that was chosen or tuned last has
sound. The engine can look for SSTV pictures on another channel than the one that is heard.

Every screen has a receiver of its own and works with that one and its radio; a screen on which nobody chose goes along with
Receive. `choice.rs` keeps the choices, and `receiver_choice` in `ribbon.rs` shows them in the windows of the parts, `radio_button` in `tablet.rs` beside the name of
each screen. A new screen or tool starts from `receiver()` or `current()`, says which radio it uses if it goes on
with one by itself, as the scan does, and never takes "the first" or "the last" one. What runs in the background names its
screen with `At::On`, because another one may be open.

The desktop app has one full screen per job: Receive, Scan, Satellites, Propagation, SSTV, Logbook, QSL cards; the log and the transmitter are also parts of Receive (`tablet/beside.rs`). They are in the menu at
the left with Recordings, Search and Settings, and the radios keep playing when the screen changes. In `apps/desktop/src`, `station.rs` holds the state and what the controls
do. `screen.rs` draws the window. `tablet.rs` and the files in `tablet` lay out the screens for the computer and the iPad: both have the
same menu, `desk.rs` and `desk_screens.rs` hold what only a computer has, and `tight`, `wide` and `letters` in `theme.rs` make sizes smaller for
a mouse. `phone.rs` and `phone` do it for the iPhone. The parts themselves come from `controls.rs`, `satellites.rs`,
`propagation.rs`, `logbook.rs`, `scan.rs`, `sstv.rs`, `rewind.rs`, `transmit.rs`, `panels.rs` and `dialogs.rs`, with the public radios from `shared.rs` and the movable borders from `borders.rs`. `scope.rs` is the spectrum with its waterfall, `measure.rs` the box to measure in it, `draw.rs` holds the drawing tools
and the world map, and `sample.rs` makes up signals. `update.rs` replaces the app with a newer version. `orbit.rs` knows the satellites and
their passes, `qo100.rs` follows the beacon of QO-100 and knows its band plan (`assets/qo100-band-plan.txt`), `talk.rs` draws its screen, `passes.rs` records passes and reminds of them, `schedule.rs` records at chosen times, and `orbit_data.rs` loads and keeps their orbits; `propagation_data.rs` does the same for shortwave conditions. `windows.rs` gives parts their own
windows. `records.rs` keeps contacts and memories, `keep.rs` the controls, `card.rs` reads the designs of QSL cards in `cards` and draws them, `cards.rs` shows and changes them, `tablet/card_editor.rs` is their editor, and `print.rs` puts them on pages. `layouts.rs` keeps arrangements of the window by name. `themes.rs` reads the themes in `themes`, and drawing code asks it for colors by what they are for. `mcp.rs` is the server for other programs and `commands.rs` what they can do; a test there checks that every
switch and option is known. `search.rs` is the search of Ctrl+K. It asks `ribbon.rs`, the settings and the lists in
`commands.rs` what there is, so new buttons made with `pictures` or `choices` and new settings are found without further
work. `ribbon.rs` draws nothing in the main window; it is the list of functions by screen. An entry with its own click handler uses `does` instead of `act` for that.

`crates` holds what all apps share and knows nothing about the interface. `apps` holds one folder per app.

Receive without an interface, into a WAV file:

```bash
cargo run --release -p perfect-sdr-engine --example record -- radio.local:1234 100.0 wfm 10 out.wav
```

## Test

```bash
cargo test --release --workspace
```

The tests need no receiver: small servers in the tests play the parts of `rtl_tcp` and SpyServer.

After adding or updating a library, check that its license fits:

```bash
python3 scripts/check_licenses.py
```

## Known limits

- Mono only, no RDS.
- 0.5 to 1766 MHz with an RTL-SDR v3, 24 to 1766 MHz with most others. The RTL-SDR Blog V4 is not supported on shortwave.
- SSTV pictures can be received, but not sent.
- When signals are identified, weak AM can look like a bare carrier, and weak data is often only recognized as data. Signals of sample radios cannot be identified.
- When you rewind, a satellite that moves fast is heard with the Doppler shift of now, so it can be a little off the frequency. Sample radios have no past.
- Levels of a real radio are relative to its full scale (dB, not dBm), and the S-meter is not calibrated.
- Only the eleven satellites named above. Their frequencies are part of the app and can be out of date.
- How LEILA's siren on QO-100 sounds exactly is not published: the app listens for any two tones that take turns evenly.
- Only the screen of QO-100 shows the frequencies of the satellite. The spectrum of the other screens shows those that arrive at the
  radio, around 740 MHz, and is not moved by the drift.
- The band plan is a rough one for Europe (IARU region 1). It does not say what you are allowed to use.
- The app cannot send on the air.
- On some networks a connection can be slow for as long as it lasts. The app notices within a second and connects again,
  up to five times in a row; if that does not help it says how much of the signal arrives.

## Contributing

Bug reports, tests with real radios and code are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). Please report security problems
privately, see [SECURITY.md](SECURITY.md).

## License

[Mozilla Public License 2.0](LICENSE). Changes to these files stay open, and the app can be offered in the App Store.

The fonts are in `apps/desktop/assets/fonts`, each with its license beside it: Roboto, Ultra and Special Elite under the Apache License 2.0; Saira,
Saira Condensed, Work Sans, Bowlby One, Old Standard, Bebas Neue and Limelight under the SIL Open Font License 1.1.
The world map `apps/desktop/assets/land.txt` with `antarctica.txt` comes from [Natural Earth](https://www.naturalearthdata.com) (public domain)
through world-atlas, see `land.LICENSE.txt` beside it. The finer map in the settings, `atlas.txt`, comes from Natural Earth
directly, see `atlas.LICENSE.txt`. The address search there asks [Photon](https://photon.komoot.io) with data of
[OpenStreetMap](https://www.openstreetmap.org/copyright) (ODbL), which also has the pictures of the streets.
The photo on one of the QSL cards is by NASA/JPL-Caltech, see [cards/README.md](cards/README.md).

`vendor` has changed copies of two parts of GPUI, Apache License 2.0; `CHANGES.md` in each folder says what and why.

Libraries that are only available under the GPL, LGPL or AGPL are not used, because their terms conflict with those of the
App Store. This includes `librtlsdr`, so `crates/source/src/rtl_usb` is a driver of its own on top of `nusb` (MIT or Apache-2.0).
The files `chip.rs` and `r82xx.rs` are adapted from [rtlsdr-nusb](https://github.com/bastibl/rtlsdr-nusb), which is based
on [webrtlsdr](https://github.com/jtarrio/webrtlsdr) and Google's Radio Receiver, and stay under the
[Apache License 2.0](LICENSES/Apache-2.0.txt). `fc0012.rs` was written for this project. Drivers with a permissive license
whose own text says that they are ported from or match `librtlsdr` were not used.
