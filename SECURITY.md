# Security

Please report security problems privately: open the
[Security tab](https://github.com/datcal/perfect-sdr/security) and choose "Report a vulnerability". Do not open a public issue.

Say what an attacker can do, how to reproduce it, and which commit you used. This is a spare-time project, so there is no
promised response time. There are no releases yet; fixes go to `main`.

## What to know when you use it

- `rtl_tcp` has no login and no encryption. Use it only in a network you trust.
- The app reads data from radios and `rtl_tcp` servers. A crash or worse caused by such data is a security problem.
- The control interface for assistants (MCP) is off by default, listens only on this computer and has no password. While it
  is on, any program on the computer can control the app. A way to reach it from another computer or a web page is a security problem.
