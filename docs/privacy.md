# Privacy policy of Perfect SDR

Valid from 25 December 2026, for the app on all systems.

**The developer of Perfect SDR collects no data about you.** There is no account, no advertising, no tracking and no usage
statistics. The project has no server that the app reports to.

## What stays on your device

Your callsign, your place, the logbook, memories, settings, recordings, pictures and the error log are files on your device.
You can delete them at any time. On an iPhone or iPad they are removed with the app, except for what you have copied elsewhere.

- **Microphone:** used only while you speak a test on the Transmit screen. The sound goes into a recording on your device.
- **Local network:** used to reach the radios, transceivers and network drives that you enter or choose.

## What the app loads from the internet

These services see the network address of your device, as with every connection, and the name and version of the app. The app
tells them neither your callsign nor your place.

| Service | What for | When |
|---|---|---|
| [CelesTrak](https://celestrak.org) and [SatNOGS DB](https://db.satnogs.org) | Orbits of satellites | Once a day, or as chosen in Settings, Satellites |
| [NOAA](https://www.swpc.noaa.gov) and [wspr.live](https://wspr.live) | Space weather and reception reports | On the Propagation screen |
| [GitHub](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) | New versions. Not on iPhone and iPad | After the start and every six hours; can be switched off in Settings, About |

Links in the app open in your browser. There the rules of the page you visit apply.

## What you can switch on

All of this is off until you set it up, and you choose where the data goes. The app knows no server of its own for it, so nothing
goes to the developer.

- **Sync** copies the logbook, memories and some settings, with your callsign and place among them, to a folder, a server of your
  own, iCloud Drive or Google Drive. [What is copied](sync.md). To stop, choose "This device" in Settings, Sync, and delete the
  files where they were kept.
- **Error reports** go to a server of your own that understands Sentry, once you have entered its address and switched on "Send
  errors to my server". A report has the error, the version of the app, the system and the last 20 lines of the error log,
  without passwords, callsign, place and names of computers. [More about it](errors.md). To stop, switch them off in Settings,
  Error log; reports that still wait are deleted. If somebody else gave you the address, that person receives the reports.
- **Radios and transceivers** in your network get the commands to tune them, and a transceiver also the user name and password
  you have entered for it.

The file of the error log only leaves your device if you send it to somebody.

## Children

The app collects no data from anybody, and so none from children.

## Questions and changes

Ask through the [issues of the project](https://github.com/datcal/perfect-sdr/issues). They are public, so do not write anything
private there. Changes to this policy are on this page, and its
[history](https://github.com/datcal/perfect-sdr/commits/main/docs/privacy.md) shows every earlier version.
