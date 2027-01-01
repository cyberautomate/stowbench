# StowBench

StowBench is a free, open source Windows app for people with 3D printers. It opens, checks, repairs, paints, cuts and saves the files you print from: STL, OBJ and 3MF.

It runs entirely on your computer. It has no account, no ads and no tracking, and it never uses the internet.

> **Status: early development.** The app can open STL, OBJ and 3MF files and show them, with the colors stored in a 3MF. It checks a model for problems and shows where they are. It can repair most of those problems, and rebuild a model that is too damaged for that. It can paint with a brush, fill areas up to sharp edges and paint bands between two heights, also on a model without colors such as an STL file. It can cut a model in two with a flat plane that can be moved and tilted, and rename, hide and save the parts. It can split a painted model into one closed part per color, with a through cut or an inlay. It can add matching holes to the faces of a cut, with pegs to join them and a test piece to find the right clearance. It can cut a model that is too big for a printer into pieces that fit, with matching numbers on the faces that go together. It can lay the parts out on the print plates of a printer, one filament to a plate if asked. It can simplify a heavy model, with a preview, and resize a model, with undo and redo, asks before unsaved changes are lost, and can save a copy in any of these formats. A 3MF keeps its colors. Slow work shows its progress and can be cancelled. The other tools are planned. Release 0.1.0 is being prepared: [how releases are made](docs/release.md). Follow the work in the [overall spec](https://github.com/cyberautomate/stowbench/issues/1).

## What the first release will do

- **Open** STL, OBJ and 3MF files, and show their colors
- **Check** a model for problems, and **repair** them
- **Resize** and **simplify** models
- **Paint** a model in several colors
- **Cut** a model with a flat plane, **split** it by color, or cut it to fit your printer
- **Connect** the parts with pegs and holes
- **Save a copy** for your slicer

## Download it

Each release has an installer and a portable zip for Windows 10 and 11, with checksums, on the releases page. The [release notes](docs/releases/0.1.0.md) explain the Windows warning for an app that is not signed yet, and how to hear about new versions, since the app never goes online.

## Build and run it

You need Windows 10 or 11 and [Rust](https://rustup.rs). Rust's installer also offers to install the Microsoft C++ build tools, which are needed too. Then, in the project folder:

```
cargo run --release
```

The first build takes several minutes. To open a model straight away, add its name:

```
cargo run --release -- samples/knot.stl
```

To see what the mesh check and repair do, open `samples/problems.stl`. It has one of every problem.

You can also drop a file on the window, or press **Open file**. The finished program is `target/release/stowbench.exe`. It also builds on Linux for development, but only Windows is supported.

To run the tests, use `cargo test`.

## Documentation

| Read this | To learn |
|---|---|
| [User guide](docs/guide/README.md) | How to use each tool, a worked example, and what every message means. Also inside the app: Guide, or F1 |
| [Product overview](docs/product-overview.md) | Who StowBench is for, what it promises and what comes when |
| [How the tools work](docs/how-the-tools-work.md) | What each tool does, step by step, in plain language |
| [File formats](docs/file-formats.md) | What STL, OBJ and 3MF can hold, and what is kept when saving |
| [Privacy](docs/privacy.md) | What "never uses the internet" means, and how to check it |
| [Speed](docs/speed.md) | How large a model can be, and how to test your own computer |
| [Making a release](docs/release.md) | How the installer and the zip are made and checked, and the manual checks before a release |
| [Architecture](docs/architecture.md) | How the program is put together |
| [How it looks](docs/design.md) | The colors, font and layout of the app, and why |
| [Glossary](GLOSSARY.md) | The words used in the app, the docs and the tickets |
| [Decision records](docs/adr/) | Why the big choices were made |
| [Contributing](CONTRIBUTING.md) | How work is planned, written up and reviewed |

## License

StowBench is licensed under the [GNU General Public License, version 3](LICENSE). You may use, change and share it. If you distribute a changed version, you must share its source code under the same license.
