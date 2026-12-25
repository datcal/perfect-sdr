# Error log and reports

## The log

The app writes what goes wrong into `errors.txt`: errors, warnings, crashes, and when a radio is lost or back. Settings, Error
log, Open the log shows it.

| System | Folder |
|---|---|
| Linux | `~/.config/perfect-sdr` |
| macOS | `~/Library/Application Support/perfect-sdr` |
| Windows | `%APPDATA%\perfect-sdr` |
| iPad | In the Files app: On My iPad, Perfect SDR, Perfect SDR |

Every entry begins with the time in UTC, the kind and the part of the app:

```
2026-12-24T21:47:03Z error sync: My server: The server did not answer: timeout: global
```

The same message is written once in ten minutes, and the next one says how often it came in between. At 1 MB the file becomes
`errors-old.txt`, and the one before that is deleted.

Left out are your passwords and accesses, the callsign, the grid locator, the sync folder, your user name, and the names of your
servers and radios on the network. Messages of the system can still say something nobody thought of, so look through the lines
before you post them.

Assistants that use [MCP](../README.md#control-by-claude-and-other-assistants-mcp) read the log with the tool `error_log`.

## Error reports

The app also makes a report of every error and crash. **Reports stay on your device.** Only if you switch on "Send error reports"
in Settings, Error log, they go to the developer, who uses them to fix the app. Then the ones that were kept until now are sent
too. The app says once, at the first start, that this is off.

"Show reports" opens every report, those that wait and those that were sent, with every word that is in it. There you can delete
them all.

- **What is in a report:** the error, where in the source code it happened, the time, the version of the app, the system and the
  kind of processor.
- **What is not:** any name or number for you or your device, the log, your settings and your contacts. From the text of the error
  the app takes out callsigns, places, texts between quotes, files and folders, addresses, frequencies and long numbers, besides
  everything that is left out of the log.
- The reports go to [Sentry](https://sentry.io), a service for this, which stores them in Germany. As with every connection it
  sees the network address they come from. Each report asks Sentry not to store it, nor the city or the provider it belongs to.
- The same error is reported once a day, and at most 20 errors a day. The last 50 reports that wait and the last 50 that were
  sent are kept, in `error-reports.json` beside `desktop.conf`.
- Without a connection they wait, also after a crash until the next start. After you switch it off nothing more is sent.

### Reports to a server of your own

If you look after several devices yourself, the reports can go to your own server instead. It has to understand Sentry, for example
[Rustrak](https://rustrak.dev), GlitchTip, Bugsink or Sentry itself.

1. Make a project on your server and copy its address, which is called DSN: `https://key@server/1`.
2. In Settings, Error log press Paste and switch on Send error reports. The developer gets nothing then.
3. Press Send a test. The line Reports says whether it has arrived.

The address stays on this device, in `accounts.json`. Sync does not copy it and programs that use MCP cannot read it. `http://`
works only inside your own network.

### In your own build

The source code has no address in it. A build sends reports to the one that is in the environment variable `PERFECT_SDR_REPORTS`
while it is built; the downloads get it from the secrets of the repository. Without one there is only a server of your own.
Everybody can read the address in the finished program. It is not in the source code only so that other builds do not send
their reports here by accident.

In a project at Sentry, switch on "Prevent Storing of IP Addresses" under Security & Privacy, and add the rule
`[Remove] [Anything] from [$user.geo.**]` under Advanced Data Scrubbing. The reports ask for the same, so this is only to be sure.
