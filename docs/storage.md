# How contacts, memories and settings are kept

Everything is in one folder: `~/.config/perfect-sdr` on Linux (or in `$XDG_CONFIG_HOME`), `~/Library/Application Support/perfect-sdr`
on a Mac and `%APPDATA%\perfect-sdr` on Windows.

| Path | Contents |
|---|---|
| `desktop.conf` | Settings of this computer, one `name = value` per line |
| `logbook/DEVICE.jsonl` | Contacts that were written on this device |
| `memories/DEVICE.jsonl` | Memories that were written on this device |
| `settings/DEVICE.jsonl` | Settings for all devices that were changed on this device, only with sync |
| `designs/DEVICE.jsonl` | Own card designs for all devices that were changed on this device, only with sync |
| `cards-shared.json` | How each card design was when this device and the others last agreed, only with sync |
| `accounts.json` | Passwords for sync and the transceiver, and access for sync. Never copied |
| `error-reports.json` | Reports of errors, those that wait and those that were sent, see [errors.md](errors.md) |
| `errors.txt`, `errors-old.txt` | The error log, see [errors.md](errors.md). On an iPad it is in the Files app |
| `cards/` | Your own designs of QSL cards, see [cards/README.md](../cards/README.md). On an iPad they are in the Files app, in Cards beside Themes |
| `themes/` | Your own themes. On an iPad they are in the Files app, under On My iPad, Perfect SDR, Perfect SDR, Themes |

`DEVICE` is a random name that a computer gets at its first start. It is the line `device` in `desktop.conf`.

## Contacts and memories

A file is only ever added to. Each line is a JSON object, and is one version of one record:

```json
{"id":"0f6c…","time":1798073157000,"fields":{"CALL":"DL0ABC","QSO_DATE":"20261223","TIME_ON":"221800","MODE":"FM"}}
{"id":"0f6c…","time":1798073190000,"deleted":true}
```

- `id` stays the same for as long as the record exists.
- `time` says when this version was written, in milliseconds since 1970. It is always later than that of the version before,
  also if that one came from a device whose clock is ahead.
- `fields` are the texts of the record. Those of a contact have the names of [ADIF](https://adif.org), and unknown ones are kept.
  Those of a memory are `NAME`, `FREQUENCY_HZ`, `MODE`, `GROUP` and `ORDER`. A shared setting has its name in `desktop.conf` as
  `id` and its value in `VALUE`; a radio on the network has the `id` `radio HOST:PORT`. A card design has the `id`
  `design NAME` in small letters and its text in `DESIGN`. Its pictures are records of their own, `picture SHA256` with
  `DATA`, so that they are written only once.

To read a logbook, take all lines of all `.jsonl` files. For each `id` the line with the latest `time` counts; at the same
time, the one from the device whose name comes later in the alphabet. If that line says `deleted`, the record is gone.
Lines that cannot be read are left out, and the app says how many there are.

This form was chosen for two reasons:

- **Safety.** An old line is never touched, so a crash can only spoil the line that is being written. The app says that a
  contact is saved only after the system has confirmed that it is on the disk.
- **Several devices.** Each device writes only its own file. Copying the files to each other, with any service, brings all
  devices to the same state. There are no conflicts, and the order in which files arrive does not matter. The app can do
  that itself, see [sync.md](sync.md), and it notices new and changed files while it runs.

Never edit a file of a device while the app runs there. To change many contacts with another program, use Export and Import.

## Settings

The real radios are `address`, `connected`, `frequency` and so on, from the second one on with `radio.NUMBER.` in front. Those
with `connected = true` are connected at the next start. Each open receiver of them is a line
`receiver = RADIO FREQUENCY_HZ MODE WIDTH_KHZ VOLUME SQUELCH OUTPUT`, with `muted` and `selected` behind it if it is.
`selected` is the receiver of the Receive screen, `on:scan`, `on:sstv` and so on that of a screen with a choice of its own, and
`heard` the one that is heard of several on one radio.
Radios with made-up signals are never written. An address at which a radio answered is a line `used = TIME ADDRESS`, with the
time in seconds since 1970, for the last eight of them.

`desktop.conf` is replaced as a whole: the new file is complete on the disk before it takes the place of the old one.
A damaged one is kept as `desktop.conf.damaged`, and what can still be read of it is used.
Only controls that differ from their first state are in it, as `set.NAME`. If you have several callsigns, each has a line
`set.Own callsign ID` with its texts as JSON, and `set.Callsign in use` has the ID of the one in use, whose texts are also in
`set.Callsign`, `set.Grid locator` and so on. The ID is the time it was added in milliseconds since 1970, `0` for the first one. Recording and control by other programs
are never written, and are ignored if someone adds them, so they do not start by themselves.
