# Making a release

*Ticket: [first public release](https://github.com/cyberautomate/stowbench/issues/32)*

A release is built by the automated checks on GitHub, from a tagged version of the source, so anyone can see how each file was made. Nobody builds release files on their own computer.

## What a release has

| File | Made by |
|---|---|
| `StowBench-<version>-setup.exe` | [Inno Setup 6](https://jrsoftware.org/isinfo.php), from [`installer/stowbench.iss`](../installer/stowbench.iss) |
| `StowBench-<version>-portable.zip` | The same folder that the installer installs: `stowbench.exe`, `LICENSE.txt`, `licenses.html`, `README.txt` and the two sample models |
| `SHA256SUMS.txt` | A SHA-256 checksum of each file, in the form that `sha256sum --check` reads |

`licenses.html` lists every library built into the app with its license, made by [cargo-about](https://github.com/EmbarkStudios/cargo-about) from [`about.toml`](../about.toml) and [`about.hbs`](../about.hbs). `about.toml` lists the licenses that may be included, all of which allow their code to be part of a GPL-3.0 program. A library with any other license stops the build, so it can't slip in unnoticed. Release 0.1.0 includes code under Apache-2.0, MIT, ISC, zlib and Unicode-3.0, and the window's fonts under the SIL Open Font License and the Ubuntu Font Licence, which allow fonts to be shipped with any program.

**The installer** installs for the person who runs it, without administrator rights, into `%LOCALAPPDATA%\Programs\StowBench`. It adds a Start menu entry, a desktop icon if asked for, and an entry in **Settings > Apps**. Its id stays the same in every version, so a new version installs over the old one. Uninstalling removes exactly what was installed. Models are never touched, and the settings in `%APPDATA%\StowBench` stay, as most Windows programs do, so that installing again keeps them. The [release notes](releases/0.1.0.md) say how to remove them.

## How it is checked

Every pull request already builds and checks all of this, with [`scripts/package.ps1`](../scripts/package.ps1) and [`scripts/install-test.ps1`](../scripts/install-test.ps1). The install test, on GitHub's Windows machine:

1. Puts a model in Documents and a file in the settings folder.
2. Installs silently, and checks that the app, its Start menu entry and its Apps entry with the right version are there.
3. Starts the installed app with a sample model, and checks that the model can be seen, as the smoke test does.
4. Uninstalls silently, and checks that the app folder, the Start menu entry and the Apps entry are gone, and that the model and the settings file are still there.
5. Unzips the portable zip and starts that app the same way.

The build's download on each pull request holds the same three files, so they can be tried before a release.

GitHub's machine is Windows Server, not a fresh Windows 10 or 11 computer, and has no slicers. So each release also needs the manual checks below.

## Steps

1. Change `version` in the top `Cargo.toml`, and write the release notes in `docs/releases/<version>.md`. They become the text of the release page, so they explain the Windows warning, how to check the download and how to follow new versions. Merge that.
2. Tag the merged commit and push the tag: `git tag v<version>` and `git push origin v<version>`.
3. The automated checks build, test and package that commit. Then [`scripts/draft-release.sh`](../scripts/draft-release.sh) checks that the tag matches the version and that the checksums are right, and makes a **draft** release with the three files and the notes. A draft is seen only by the project's maintainers.
4. Download the files from the draft and do the manual checks below. Write the results in [the record](#manual-checks) and merge it.
5. Publish the draft. Only then can others see it, and only if the repository is public.

## Signing

The first release is not signed, so Windows SmartScreen warns about it until enough people have run it. The release notes say what the warning means and how to go on. The plan is to apply to the [SignPath Foundation](https://signpath.org), which signs open source projects for free, once the project is public. *([Decision](https://github.com/cyberautomate/stowbench/issues/10))*

## Manual checks

Copy this list into the release's notes on the record below, and tick each item.

**On a fresh Windows 10 computer and a fresh Windows 11 computer** (a new virtual machine is fine):

- [ ] The checksums of the three files match `SHA256SUMS.txt`.
- [ ] The installer starts, after **More info > Run anyway** if SmartScreen warns. It asks for no administrator rights.
- [ ] StowBench is in the Start menu and starts. **About** shows the right version.
- [ ] Open `samples/knot.stl` from the install folder, turn it, and open the guide with F1.
- [ ] **Settings > Apps** lists StowBench with the right version. Uninstalling removes it and its Start menu entry, and leaves a model in Documents alone.
- [ ] The portable zip unzips and its `stowbench.exe` starts and opens a model.

**In real slicers**, with a model painted and split in StowBench, then saved for each slicer:

- [ ] Bambu Studio opens the painted 3MF with the same colors in the same places.
- [ ] OrcaSlicer opens the painted 3MF with the same colors in the same places.
- [ ] PrusaSlicer opens the painted 3MF with the same colors in the same places.
- [ ] Each slicer opens the split 3MF as separate parts, and slices them without errors.
- [ ] Each slicer opens an STL and an OBJ saved by StowBench at the right size.

## Record

| Version | Checked on | By | Result |
|---|---|---|---|
| 0.1.0 | | | Not checked yet |
