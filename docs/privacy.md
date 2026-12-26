# Privacy policy of Perfect SDR

Valid from 25 December 2026, for the app on all systems.

**The developer of Perfect SDR collects no data about you.** There is no account, no advertising, no tracking and no usage
statistics. Only if you switch it on, the app sends reports of errors and crashes, which do not say who you are.

## What stays on your device

Your callsign, your place, the logbook, memories, settings, recordings, pictures, the error log and the error reports are files
on your device. You can delete them at any time. On an iPhone or iPad they are removed with the app, except for what you have copied elsewhere.

- **Microphone:** used only while you speak a test on the Transmit screen. The sound goes into a recording on your device.
- **Local network:** used to reach the radios, transceivers and network drives that you enter or choose.

## What the app loads from the internet

These services see the network address of your device, as with every connection, and the name and version of the app. The app
tells them neither your callsign nor your place, except for what you look for on the map in the settings, as described below.

| Service | What for | When |
|---|---|---|
| [CelesTrak](https://celestrak.org) and [SatNOGS DB](https://db.satnogs.org) | Orbits of satellites; the list of all satellites with their frequencies | Once a day, or as chosen in Settings, Satellites; the list once a week when the Satellites screen is used on a computer |
| [NOAA](https://www.swpc.noaa.gov) and [wspr.live](https://wspr.live) | Space weather and reception reports | On the Propagation screen |
| [GitHub](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement) | New versions. Not on iPhone and iPad | After the start and every six hours; can be switched off in Settings, About |

Links in the app open in your browser. There the rules of the page you visit apply.

The address search in Settings, Callsign and place, sends the address you type to
[Photon](https://photon.komoot.io), a service of komoot in Germany, when you press Find. The app neither keeps it nor writes it
into the error log. The map there is on your device
until you make it so large that it shows streets. Those pictures come from [OpenStreetMap](https://www.openstreetmap.org), run by the
[OpenStreetMap Foundation](https://osmfoundation.org/wiki/Privacy_Policy), which sees what part of the map you look at. The
pictures stay on your device for about a week. If you type the grid locator, neither of them is asked.

## What you can switch on

All of this is off until you set it up.

- **Error reports** go to the developer once you switch on "Send error reports" in Settings, Error log. They are used only to find
  and fix errors.
  - A report has the error, where in the source code it happened, the time, the version of the app, the system and the kind of
    processor. There is no name or number for you or your device in it, and the app takes out callsigns, places, names, files and
    addresses. [More about it](errors.md).
  - Until you switch it on, reports are only kept on your device. Then those are sent too. "Show reports" shows every word of
    them, before and after they are sent, and can delete them from your device.
  - The reports are stored by [Sentry](https://sentry.io/privacy/) (Functional Software, Inc.) for the developer in Germany,
    and deleted after 30 days. Sentry sees the network address of your device, as with every connection, but is asked not to
    store it.
  - To stop, switch it off again. Because the reports do not say whose they are, the developer cannot find yours among them.
  - If you enter the address of a server of your own, or one that somebody gave you, the reports go there and not to the developer.
- **Sync** copies the logbook, memories and some settings, with your callsign and place among them, to a folder, a server of your
  own, iCloud Drive or Google Drive, whichever you choose. Nothing of it goes to the developer. [What is copied](sync.md). To stop,
  choose "This device" in Settings, Sync, and delete the files where they were kept.
- **Radios and transceivers** in your network get the commands to tune them, and a transceiver also the user name and password
  you have entered for it.

The file of the error log only leaves your device if you send it to somebody.

## Children

The app collects no data that says who somebody is, and so none about children.

## Questions and changes

Ask through the [issues of the project](https://github.com/perfect-sdr/perfect-sdr/issues). They are public, so do not write anything
private there. Changes to this policy are on this page, and its
[history](https://github.com/perfect-sdr/perfect-sdr/commits/main/docs/privacy.md) shows every earlier version.
