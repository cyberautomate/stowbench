# Privacy

**StowBench never uses the internet.** Your models never leave your computer unless you send them somewhere yourself.

## What that means

- There is no account and no sign-in.
- There are no ads and no usage tracking.
- The app does not look for updates. To get a new version, visit the project page.
- Printer sizes and the user guide come with the app.
- Links to websites open in your browser, and only when you click them.
- Crash reports stay on your computer.

## What is stored on your computer

| What | Why | How to remove it |
|---|---|---|
| Your settings: the unit, the light or dark look, and the size and place of the window | So you don't have to set them each time | Close the app and delete the folder below |
| A list of recently opened files *(not built yet)* | So you can reopen them quickly | Clear it, or turn it off |
| A crash report, if the app has a fault | So you can choose to include it in a problem report | Delete the file |

The [speed test](speed.md) also makes a large model in the Windows folder for temporary files, and removes it as soon as it has been opened.

Everything else is in one folder, `%APPDATA%\StowBench`. **About** at the bottom left has a button that shows it.

## Links

The app has one link, to the project page, in the **About** window. It opens in your browser, and only when you click it. Point at it to see the address first.

## Crash reports

If StowBench has a fault, it writes a small text file and tells you where it is. The file is never sent anywhere. You can read it, delete it, or add it to a problem report yourself. It has:

- The version of StowBench, the date and time, and the type of system
- The name of the graphics card and its driver
- The place in the source code where the fault is
- The error message, but only if it can't have anything from your files in it. Otherwise the report says that it was left out

It has no model data, file names, part names or folder names. To see one, start the app with `stowbench.exe --crash-test`. It then stops on purpose and writes a report.

A few kinds of crash, such as one inside a graphics driver, stop the app before it can write a report.

## How it is checked

These checks run on every change to the code. The change is refused if one of them fails.

1. **The libraries.** StowBench is built from about 180 open source libraries. A test reads the source code of every one, and fails if it finds code for network connections. Seven libraries mention networking without using it. They are listed in [the test](../crates/app/tests/offline.rs), each with the reason.
2. **The finished app.** Windows apps contain the name of each part of Windows they use. The same test fails if the app has the name of a part that makes connections.
3. **The running app.** [A script](../scripts/offline-test.ps1) starts the app on Windows, opens a model, closes the app and makes it crash. Meanwhile, Windows writes down every connection, opened port and address lookup. The script fails if one of them came from StowBench. It also watches a program that does go online, to prove that the watching works.

## How to check for yourself

You don't have to take our word for it:

1. **Block it.** In Windows Defender Firewall, add an outbound rule that blocks `stowbench.exe`. Everything still works.
2. **Watch it.** Open Resource Monitor in Windows, and choose the Network tab. StowBench is not in the list of processes with network activity.
3. **Read it.** Look through the source code, or run the checks above. `cargo test --test offline` runs the first two. The script for the third needs an administrator.

**What Windows does by itself:** when you choose where to open or save a file, you see the normal Windows window for that. It can show network drives and cloud folders such as OneDrive, and Windows may go online to list them. StowBench only gets the name of the file you choose. If that file is on a network drive or in the cloud, Windows fetches or stores it for you.
