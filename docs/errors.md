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

## Reports to a server of your own

The app can also send errors to a server that understands Sentry, for example [Rustrak](https://rustrak.dev), GlitchTip,
Bugsink or Sentry itself. This helps if you look after several devices, or cannot get at the file on one of them.

1. Make a project on your server and copy its address, which is called DSN: `https://key@server/1`.
2. In Settings, Error log press Paste and switch on Send errors to my server.
3. Press Send a test. The line says whether it has arrived.

- It is off until you do this, and the app has no address of its own: neither the source code nor the downloads contain one.
- The address stays on this device, in `accounts.json`. Sync does not copy it and programs that use MCP cannot read it.
- `http://` works only inside your own network.
- A report has the error, the version of the app, the system, and the last 20 lines of the log, all without what is left out above.
  There is no name of the device in it. As with every connection, your server sees the network address it comes from.
- Only errors and crashes are sent, no warnings: the same one once an hour, and at most 20 an hour.
- Without a connection up to 50 reports wait, also after a crash until the next start. Switching it off deletes them.
