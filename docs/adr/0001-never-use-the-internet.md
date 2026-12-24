# StowBench never uses the internet

The app makes no network connections at all, not even to look for updates. "It never connects" is a promise anyone can test with a firewall. "It connects only for harmless reasons" has to be trusted.

## Considered Options

- **Look for updates only when asked.** More convenient, but it brings networking code into the app and weakens the promise.
- **Never connect.** Chosen.

## Consequences

- People must check the project page for new versions themselves, including for security fixes.
- Printer sizes, help and everything else must come with the app.
- Crash reports stay on the computer unless the person sends them.
- Libraries that open network connections cannot be used.
