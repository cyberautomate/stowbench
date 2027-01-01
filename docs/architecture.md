# Architecture

This page is for people who want to understand or change the code. It describes the whole planned structure. So far the engine opens, checks, resizes, repairs, rebuilds, simplifies, paints, cuts and saves STL, OBJ and 3MF files, with undo and redo, and the app shows them.

## The two halves

```mermaid
flowchart LR
  File["STL, OBJ or 3MF file"] --> Engine
  subgraph StowBench
    Engine["Engine<br/>models, commands, files"]
    App["App<br/>window, 3D view, tool panels"]
    App -- "commands" --> Engine
    Engine -- "model and progress" --> App
  end
  Engine --> Copy["Saved copy"]
```

**The engine** knows about models. It opens files, checks and changes models, and saves them. It has no window and does not know one exists.

**The app** is what you see. It turns clicks into commands, and draws what the engine reports.

They are separate so that every tool can be tested without a window. It also means other programs could use the engine later.

In the source code, the engine is `crates/engine` and the app is `crates/app`.

The app opens files and runs the mesh check on background threads, so the window never freezes. Each of these jobs shares a small `Progress` value with the window. The job writes down how far it is, and the window can ask it to stop. The job looks for that request every few thousand triangles. Opening another file cancels the one before it. The check looks at one mesh at a time, wherever its parts are placed. Its result is kept for as long as that mesh is in the undo history, so nothing is checked twice. The graphics card works out how each triangle faces, so only points and triangles are sent to it. To draw paint, the app puts the triangles with the same filament together and draws each group in its color. It does this for blocks of 16,384 triangles, so a brush stroke only prepares the blocks that it touches again. Copies of the same shape share one mesh, in memory and on the graphics card.

## What a model looks like in memory

- A **model** has a list of parts and a palette of filaments. Parts can belong to a group, which slicers move together.
- A **part** has a name, a position, a mesh and paint.
- A **mesh** is a list of points, and triangles that refer to those points. Triangles share points, so the engine knows which ones touch.
- **Paint** is stored beside the mesh, not in it. It says which filament covers each triangle, and how a triangle is divided if it has more than one.
- **Cut faces** remember their partner on the other part.

All lengths are in millimetres. Files in other units are converted when opened.

## How a change happens

1. The app sends a command, such as "resize to 80 mm tall".
2. The engine runs it in the background on a copy of the affected parts.
3. It reports progress, and can be cancelled.
4. If it succeeds, the changed parts replace the old ones and the old ones go into the undo history.
5. If it fails or is cancelled, the open model is exactly as it was.

The commands are in `crates/engine/src/edit.rs`. Resizing only changes where each part is placed and how it is stretched, not its mesh. It takes no noticeable time, so the app runs it without the background steps. Repairing works on the meshes and takes all the steps. It uses the same surface that the mesh check makes (`check.rs`), changes it in rounds (`repair.rs`), and closes each hole on its own (`fill.rs`). Rebuilding makes a new mesh from a grid of cubes (`rebuild.rs`), with a sorted tree of triangles to find what is nearest (`tree.rs`). Simplifying (`simplify.rs`) gives a model that is only shown at first. The app keeps it beside the open one until the person applies it. Changes to the palette and fills are in `color.rs`, and `paint.rs` divides triangles and knows which of their pieces touch each other. Paint is stored in blocks too. Models in the undo history share every block that is the same. The brush is in `brush.rs`, and the height band in `band.rs`. Cutting (`cut.rs`) divides the triangles that cross the plane, sorts the rest by side, and closes each part with a cut face made by the `spade` library's triangulation. It then gives the divided triangles their paint again. Splitting by color (`split.rs`) turns the paint pieces into real triangles, finds each color's areas and the loops along their edges, and closes each area with a face across its loops (laid flat and filled by `spade`, then smoothed in height only) or with an inlay: a copy of the area moved straight inwards and joined by walls, or, where that crosses something, an inner side built from a grid of small cubes (`split/shell.rs`). A face whose loop steps straight up a wall is built across a straightened copy of the loop, joined to it by a strip. Every new piece is checked for crossing before it is kept, and the other way is tried when one fails. Connectors (`connect.rs`) find flat faces of two parts that lie on each other, choose places for pegs by the room round them, and cut each hole by filling the face again around its outline (with `spade`) and adding walls and a floor. Each hole is checked against the rest of the part, and the pegs are new parts. Fitting to a printer (`fit.rs`) suggests cuts square to the axes, measures the pieces that any cuts leave by clipping triangles to the boxes between cuts, then cuts with `cut.rs`, adds connectors, and engraves numbers as shallow holes of seven strokes, with the connectors' hole cutting. Arranging (`arrange.rs`) draws each group's outline from above on a grid of squares for 24 turns, and packs the outlines onto plates largest first, each dropping onto the filled height of the plate's columns. The plates are kept in `Model::plates`. The edge fill is in `color.rs`; the app finds its area with the brush's prepared neighbors, so it can show it before a click. The app shows such a change as a preview with its own `ViewModel`, and puts it in the history only when the person paints it. It first prepares the tree and the neighbors of all triangles, which the app does in the background. After that, each step of a stroke looks only at triangles near the mouse. The app replaces the last step in the history until the mouse button is let go. Work that can be shared goes to all processor cores (`parallel.rs`). Progress uses the same `Progress` value as opening and saving (`progress.rs`).

The user guide is the Markdown in `docs/guide`, built into the app with its pictures and the example model (`crates/app/src/guide.rs`). A small reader shows its headings, lists, bold words, links between pages and pictures, so the guide opens without the internet and the same pages read well on GitHub.

The history is a list of models. Undo and redo move along it. The app remembers which of them was last in a file, so it knows when closing would lose changes (`crates/app/src/leave.rs`). The app also keeps the meshes it has already prepared and sent to the graphics card, and only prepares the ones that changed.

Every tool works this way, so undo, progress and cancel are written only once. Parts that don't change are shared between history steps rather than copied, which keeps memory use down.

## Opening and saving

Each format has a reader and a writer. All readers produce the same kind of model, so tools never need to know which file it came from.

Readers assume that a file may be damaged or harmful. Writers save to a temporary file, check it, and then rename it. See [File formats](file-formats.md).

## Libraries

StowBench uses existing open source libraries for groundwork. The tools and the design are its own. Anything not marked **Decided** is a proposal, to be confirmed in its ticket.

| Job | Library | Notes |
|---|---|---|
| Window and panels | egui, through eframe | **Decided.** See [the record](adr/0004-egui-and-wgpu.md). MIT or Apache-2.0 |
| 3D view | wgpu | **Decided.** See [the record](adr/0004-egui-and-wgpu.md). MIT or Apache-2.0 |
| File open and save windows | rfd | **Decided.** Uses the normal Windows dialogs. MIT |
| STL | Our own reader and writer | **Decided.** The format is small, and our own reader can say exactly what is wrong with a damaged file |
| Joining triangles | rustc-hash | **Decided.** Finds matching corners quickly. MIT or Apache-2.0 |
| OBJ | Our own reader and writer | **Decided.** Only a small part of the format matters here, and our own reader can name the line that is wrong |
| 3MF | Our own reader and writer | **Decided.** The libraries we tried could not open real slicer files. See [the record](adr/0007-our-own-3mf-reader.md) |
| Slicer settings | serde_json | **Decided.** Reads the filament list of Bambu Studio and OrcaSlicer. MIT or Apache-2.0 |
| Zip archives | zip | **Decided.** For 3MF. MIT |
| XML text | quick-xml | **Decided.** For 3MF. Reads a file piece by piece, so large models don't fill the memory. MIT |
| Cutting with a plane | Our own, with spade for the cut face | **Decided.** See [the record](adr/0009-our-own-plane-cut.md). spade is MIT or Apache-2.0 |
| Connector holes | Our own, with spade for the face around each hole | **Decided.** No general way of combining solids is needed, because holes start on flat faces. See [the record](adr/0010-connector-holes-on-flat-faces.md) |

Every library must have a license that works with GPL-3.0, and must not make network connections.

## How it is tested

Most tests use one route: open a file with the engine, apply commands, and inspect or save the result. That is the same route the app uses.

- **Open, save, open again** must give the same model, for everything the format can hold.
- **Any tool that makes parts** must produce parts that pass the mesh check.
- **Damaged files** must give an explanation and never crash the app.
- **Offline checks** confirm that nothing connects to the internet. [The privacy page](privacy.md#how-it-is-checked) explains them.
- **Speed checks** run on a generated model of 2 million triangles, the [agreed target](https://github.com/cyberautomate/stowbench/issues/9). They fail if a job takes too long. [The speed page](speed.md) has the results.
- **The guide** must explain every message the app can show, have a page with a picture for every tool, and have no broken links or unused pictures (`crates/app/src/guide.rs`). A new kind of error doesn't build until its test lists it.
- **The installer and the portable zip** are made on every pull request, installed, started with a sample and uninstalled on Windows (`scripts/install-test.ps1`). A library under a license that doesn't fit GPL-3.0 stops the build. [Making a release](release.md) has the details.
- **By hand, for each release:** the [manual checks](release.md#manual-checks) on fresh Windows 10 and 11 computers and in real slicers, and a test print of the connectors.

Test models are made by us or generated by code, so that anyone may use them.
