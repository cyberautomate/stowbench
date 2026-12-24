# File formats

StowBench opens and saves three formats. They hold different things, so changing format can lose information.

## What each format can hold

| | STL | OBJ | 3MF |
|---|---|---|---|
| Shape | Yes | Yes | Yes |
| Real-world unit | No | No | Yes |
| Named parts | Not reliably | Yes | Yes |
| Colors | Not in standard files | Through a separate file | Yes |
| Print settings | No | No | Yes, in each slicer's own way |

**Use 3MF** when you can. Use STL when another program needs it.

Colors in OBJ files are not planned for the first release. A painted model saved as OBJ or STL loses its colors, and the app says so before saving.

## What is inside a 3MF

A 3MF file is a zip archive. If you rename a copy to end in `.zip`, you can look inside. It holds:

- **The main model file.** This lists the parts, their positions and the unit.
- **Extra part files, sometimes.** Bambu Studio stores each part in its own file and has the main file point to it. [Programs that don't follow those links can't open the model](https://dev.to/bubudong/why-prusaslicer-cant-open-your-bambu-3mf-and-how-i-flattened-the-3mf-production-extension-in-the-3p36).
- **Slicer data.** Print settings, plates, supports and preview pictures. Each slicer has its own way of storing these.

StowBench reads the shapes, the parts, their names and positions, and the unit. It follows links between files inside the archive. Part names are not where the 3MF standard puts them: Bambu Studio and OrcaSlicer keep them in `Metadata/model_settings.config`, and PrusaSlicer in `Metadata/Slic3r_PE_model.config`. PrusaSlicer also joins all the pieces of an object into one mesh, and that second file says which triangles belong to which piece.

Shapes that only guide the slicer, such as support blockers, are left out, and the app says how many there were.

A few 3MF features describe shapes without ordinary triangles, such as beam lattices. StowBench doesn't know these. It opens the rest of the model and says that it may be incomplete.

StowBench has [its own 3MF reader](adr/0007-our-own-3mf-reader.md).

## What is inside an OBJ

An OBJ is a text file. Lines that start with `v` are points, lines that start with `f` are faces, and a line that starts with `o` begins a new part. A face can have more than three corners, even with dents in its outline, so StowBench divides it into triangles. If a line can't be read, the app says which line it is.

## How colors are stored

There is a standard way to color a 3MF, but slicers mostly store painted color in their own way:

| Slicer | Where paint is stored on each triangle |
|---|---|
| Bambu Studio, OrcaSlicer | `paint_color` |
| PrusaSlicer | `slic3rpe:mmu_segmentation` |

The value is not a color. It says which filament to use. It can also divide one triangle into smaller ones with different filaments, which is how slicers draw a smooth line across a large flat triangle.

To find the color of a spot, StowBench looks in this order:

1. Paint on that spot
2. The filament chosen for the part
3. The filament chosen for the whole object
4. The first filament

This follows [a published description of Bambu and Orca files](https://dev.to/joyfunc/whats-actually-inside-a-bambuorca-3mf-24p0). These formats have no official specification that we have found, so StowBench must be tested against files from each slicer and version.

## What StowBench keeps in a 3MF

When you save a 3MF, StowBench writes the model for the slicer you choose: Bambu Studio or OrcaSlicer, PrusaSlicer, or general use. It lists what will be left out before it saves.

| Kept | Left out |
|---|---|
| Shape and size | Print settings |
| Part names and positions | Plates |
| Painted colors | Painted supports and seams |
| Filament names and colors | Preview pictures |

Settings are left out because they describe the model as it was. After a cut or a resize, many no longer apply. The [decision record](adr/0006-saved-3mf-drops-slicer-settings.md) explains the choice.

## Files from strangers

People download models from all over the web, so StowBench treats every file as possibly damaged or harmful. An archive may unpack to at most 100 MB, or 100 times its own size if that is more. A model may have at most 10,000 parts, and parts can't contain themselves. StowBench never runs anything found in a file, and never follows a link to somewhere outside it.
