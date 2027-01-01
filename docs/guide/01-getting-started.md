# Getting started

StowBench changes the files that 3D printers print from. It does not print or slice. You make a model ready here, save a copy, and open that copy in your slicer, such as Bambu Studio, OrcaSlicer or PrusaSlicer.

StowBench never uses the internet. Your models stay on your computer.

## Install it

Download StowBench from the project's releases page. Take the installer (`StowBench-<version>-setup.exe`) to add it to the Start menu, or the portable zip to run it from a folder without installing. It needs Windows 10 or 11, 64-bit. If Windows says it protected your PC, choose **More info**, then **Run anyway**: the app is not signed yet, which the release page explains. Uninstall it from **Settings > Apps**; your models are never touched.

StowBench can't tell you about new versions, because it never goes online. Watch the project's releases on GitHub to hear of them. **About** shows the version you have, and **Licenses of the libraries** lists the open source projects it is built with.

## Words you will meet

- **Model:** the thing you print, as it is stored in a file.
- **Mesh:** the surface of a model, made of many small flat triangles.
- **Part:** one closed piece of a model. A file can have several parts, such as a body and a hat.
- **Group:** parts that a slicer keeps together on the plate.
- **Filament:** the plastic your printer melts. In StowBench, each color you paint with is a filament.
- **Slicer:** the program that turns a model into instructions for your printer.

## The window

- **Left:** the buttons to open and save, **Undo** and **Redo**, and the tools. The chosen tool is marked in a warm color. At the bottom are **Settings** (the unit and the theme), **Guide** and **About**.
- **Middle:** the model. Turn it, move it and zoom in. A line at the bottom says how, and **Fit to window** brings the whole model back.
- **Right:** the name and size of the model, then the settings of the tool you chose in a box of their own, with its main button in the warm color. Under that are the mesh check, and the filaments and parts, which open with a click on their title.

## What to do first

1. Open a file. See [Open and view](02-open-and-view.md).
2. Look at the **Mesh check** on the right. If it says **Ready to print**, the model is fine. If not, see [Mesh check and Repair](05-check-and-repair.md).
3. Choose a tool on the left. Each tool has its own page in this guide.
4. Save a copy. See [Save a copy](03-save-a-copy.md). StowBench never changes your original file unless you choose to replace it.

Every change can be undone with **Undo** (Ctrl+Z), and done again with **Redo** (Ctrl+Y).
