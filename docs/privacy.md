# Privacy

**StowBench never uses the internet.** Your models never leave your computer unless you send them somewhere yourself.

## What that means

- There is no account and no sign-in.
- There are no ads and no usage tracking.
- The app does not look for updates. To get a new version, visit the project page.
- Printer sizes and the user guide come with the app.
- Links to websites open in your browser, and only when you click them.

## What is stored on your computer

| What | Why | How to remove it |
|---|---|---|
| Your settings: the unit, the light or dark look, and the size and place of the window | So you don't have to set them each time | Close the app and delete the folder `%APPDATA%\StowBench` |
| A list of recently opened files *(not built yet)* | So you can reopen them quickly | Clear it, or turn it off |
| A crash report, if the app stops unexpectedly *(not built yet)* | So you can choose to include it in a problem report | Delete the file |

Crash reports contain technical details about the failure. They do not contain your model. They are never sent automatically.

## How to check for yourself

You will not have to take our word for it:

1. **Block it.** Block StowBench in Windows Firewall. Everything will still work.
2. **Watch it.** Use a network monitor while the app runs. It should show no connections.
3. **Read it.** The source code will be public, and automated checks fail if a networking library is added or the running app opens a connection. See [the ticket for these checks](https://github.com/cyberautomate/stowbench/issues/18).

This page describes the planned behavior. The checks will be in place before the first public release.
