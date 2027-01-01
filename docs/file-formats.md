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

### How to read the paint value

All three slicers use the same code. The value is a list of numbers from 0 to 15, written as hexadecimal digits. The **last digit comes first**. Each number describes one triangle:

- **Lowest two bits:** how many sides are split in half. If this is 0, the triangle is not divided.
- **Highest two bits, if it is not divided:** the filament. 0 means not painted, and 1 and 2 are filaments 1 and 2. 3 means that the next number, plus 3, is the filament. If that next number is 15, the one after it is added too, and so on.
- **Highest two bits, if it is divided:** which corner to start from. The pieces follow, last piece first. Each piece can be divided again.

Call the corners A, B and C, starting from that corner, and the middles of the sides AB, BC and CA. The pieces are then, first to last:

| Sides split | Pieces |
|---|---|
| 1 | A B BC, then BC C A |
| 2 | A AB CA, then AB B CA, then B C CA |
| 3 | A AB CA, then AB B BC, then BC C CA, then AB BC CA |

For example, `8` is filament 2, and `0C` is filament 3.

This comes from reading the public source code of PrusaSlicer and Bambu Studio. We checked it by slicing a painted slab with PrusaSlicer 2.7.2: in all 142 painted pieces, it printed with the filament that StowBench shows. That check is one of our tests.

### Where the filament list is

Bambu Studio and OrcaSlicer keep it in `Metadata/project_settings.config`, as `filament_colour` and `filament_settings_id`. PrusaSlicer keeps it in `Metadata/Slic3r_PE.config`, under the same names. There, an `extruder_colour` is used instead of the filament's color if it is set.

### Which color a spot has

To find the color of a spot, StowBench looks in this order:

1. Paint on that spot
2. The filament chosen for the part
3. The filament chosen for the whole object
4. The first filament

This follows [a published description of Bambu and Orca files](https://dev.to/joyfunc/whats-actually-inside-a-bambuorca-3mf-24p0). These formats have no official specification that we have found, so StowBench must be tested against files from each slicer and version.

### Colors that are not from a slicer

A 3MF can also list materials or plain colors, and say which one each triangle has. StowBench uses these if no slicer listed its filaments. Each material becomes a filament, even if two have the same color. Plain colors become one filament for each different color.

The standard also allows things that a filament printer can't do. If the corners of a triangle have different colors, StowBench shows the first one, and says that the colors were simplified. Pictures and mixtures of materials are not read, and the app says so.

Colors that change at a certain height, or inside a helper shape, are print settings, so they are not shown.

## Why a 3MF is saved for one slicer

A 3MF can hold parts that belong together, such as a lamp and its shade. The slicer must keep them in place beside each other. StowBench calls this a group. Slicers disagree on how to store one:

- **The standard way** is an object made of components, each with its own position. Bambu Studio and OrcaSlicer read this, but take the names of the parts from their own file, `Metadata/model_settings.config`.
- **PrusaSlicer** turns each component into a separate object and drops it onto the bed. A lampshade would land beside the lamp. So for PrusaSlicer, StowBench joins the group into one mesh, and lists which triangles belong to which part in `Metadata/Slic3r_PE_model.config`.

No single file works well in all of them, which is why the save window asks. **Another program** writes only what the standard describes.

A shape that is used many times is stored once, so copies hardly make the file larger.

A file stores a part's place, turn and size separately from its shape, and slicers read these well. The exception is a part that was turned and then stretched in one direction, which makes it lean. Not every slicer handles that, so StowBench moves the points of the shape itself instead.

## What StowBench keeps in a 3MF

When you save a 3MF, StowBench writes the model for the slicer you choose: Bambu Studio or OrcaSlicer, PrusaSlicer, or general use. It lists what will be left out before it saves.

| Kept | Left out |
|---|---|
| Shape and size | Print settings |
| Part names, and positions beside each other | Plates made in the slicer |
| Painted colors | Painted supports and seams |
| Filament names and colors | Preview pictures |
| Names of the printer and profiles, for Bambu Studio and OrcaSlicer | |

Plates made with StowBench's [Arrange](how-the-tools-work.md#arrange-on-print-plates) are kept:

- **For Bambu Studio and OrcaSlicer**, each group is moved to its plate in their grid of plates, and `Metadata/model_settings.config` lists the plates. Each `<plate>` has its number (`plater_id`), a name, whether it is locked, and a `<model_instance>` for each object on it, with the object's number (`object_id`), which copy it is (`instance_id`) and a number of its own (`identify_id`). The slicers count the plates from the list and place each part on the plate under it.
- **For PrusaSlicer**, nothing moves: PrusaSlicer 2.9 reads beds side by side, a fifth of a bed apart, as StowBench lays them out. It shows up to nine.
- **For any program**, the file also has `Metadata/StowBench_plates.config`, a line of JSON such as `{"size":[256.0,256.0],"count":3,"layout":"bambu"}`: the size of a plate in millimetres, the number of plates, and whether they are in a row (`row`) or in Bambu Studio's grid (`bambu`). StowBench reads it to open the file with the same plates. Other programs ignore it. Which parts were moved by hand is not saved.

Settings are left out because they describe the model as it was. After a cut or a resize, many no longer apply. The [decision record](adr/0006-saved-3mf-drops-slicer-settings.md) explains the choice.

### How colors are saved

| Saved for | Paint | Filaments |
|---|---|---|
| Bambu Studio, OrcaSlicer | `paint_color`, exactly as it was | Colors, and the names of filament profiles, in `Metadata/project_settings.config`. Names that people type are left out |
| PrusaSlicer | `slic3rpe:mmu_segmentation`, exactly as it was | Colors only, in `Metadata/Slic3r_PE.config` |
| Another program | One color for each triangle: the one that covers most of it | Names and colors in a standard `basematerials` list |

**Bambu Studio and OrcaSlicer** only show the colors of a file that says Bambu Studio made it and that names a printer. The [decision record](adr/0008-colors-need-the-name-bambu-studio.md) explains what StowBench writes.

**PrusaSlicer** opens the file as a project, with a general printer that can change filaments. The filament names are left out, because PrusaSlicer would look for its own profiles with those names and change their settings. If you already chose your printer, pick **Import 3D models only** when PrusaSlicer asks. The paint stays, in the colors of the filaments you have loaded.

**A mirrored part** in a group for PrusaSlicer needs its paint rewritten, because joining turns its triangles around. Where paint splits two sides of a triangle, there is no way to write the same pieces with one split, so StowBench writes two splits of one side. The pieces are the same.

A model with colors is moved to the middle of the bed, unless it came from the same slicer and has its place already.

## What StowBench keeps in an STL or OBJ

An STL becomes one shape, and loses the names of its parts. An OBJ keeps the parts and their names. Neither records a unit, so StowBench writes millimetres, which slicers expect. Every part is written where it sits in the model.

## Files from strangers

People download models from all over the web, so StowBench treats every file as possibly damaged or harmful. An archive may unpack to at most 100 MB, or 100 times its own size if that is more. A model may have at most 10,000 parts, and parts can't contain themselves. StowBench never runs anything found in a file, and never follows a link to somewhere outside it.
