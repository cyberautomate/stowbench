# StowBench

The words StowBench uses for 3D models and the things people do to them. The app, the docs and the tickets all use these terms.

## Models

**Model**:
Everything in the file you have open: one or more **Parts** and a **Palette**.
_Avoid_: Project, scene, document

**Part**:
One named object in a **Model** that can be shown, hidden and saved by itself.
_Avoid_: Object, body, component, volume

**Group**:
**Parts** that a slicer moves together, so they stay in place beside each other. A **Part** can be alone in its **Group**.
_Avoid_: Object, assembly

**Loose Piece**:
A section of a **Part** that does not touch the rest of it.
_Avoid_: Shell, island, fragment

**Mesh**:
The surface of a **Part**, made of connected triangles.
_Avoid_: Geometry, polygon soup

**Closed**:
Describes a **Mesh** that completely surrounds a solid, with no **Holes**.
_Avoid_: Watertight, manifold, solid

**Original File**:
The file a **Model** was opened from.
_Avoid_: Source file

## Problems and fixes

**Mesh Check**:
The report of every **Mesh Problem** in a **Model**.
_Avoid_: Validation, analysis, diagnostics

**Mesh Problem**:
A fault in a **Mesh** that can make a print fail, such as a **Hole** or a face pointing the wrong way.
_Avoid_: Error, defect

**Hole**:
A place where triangles are missing from a **Mesh**. It is a fault, unlike a **Socket**, which is made on purpose.
_Avoid_: Gap, opening

**Repair**:
A fix for **Mesh Problems** that leaves the rest of the surface unchanged.
_Avoid_: Heal, clean

**Rebuild**:
The replacement of a whole **Mesh** with a new **Closed** one that closely follows it.
_Avoid_: Remesh, voxelize

**Simplify**:
A reduction in the number of triangles in a **Mesh** that keeps its shape close to what it was.
_Avoid_: Decimate, reduce

## Color

**Palette**:
The ordered list of **Filaments** a **Model** uses.
_Avoid_: Color list, materials

**Filament**:
One entry in the **Palette**, with a name and a color. Two **Filaments** can have the same color.
_Avoid_: Material, extruder, slot

**Paint**:
The record of which **Filament** covers each spot on a **Part**. It does not change the shape.
_Avoid_: Texture, segmentation

**Color Area**:
A connected patch of surface covered by one **Filament**.
_Avoid_: Region, island

## Cutting and joining

**Cut**:
The division of a **Part** into two or more **Parts** by a flat plane.
_Avoid_: Slice, which means preparing a print

**Split by Color**:
The division of a painted **Part** into one **Part** for each **Filament**.
_Avoid_: Separate, explode

**Cut Face**:
The flat surface that closes a **Part** where it was divided. It gets the **Part**'s own **Filament**. The two **Cut Faces** of a **Cut** are partners, which connectors use to line up.
_Avoid_: Cap, seam

**Peg**:
A small **Part** that fits into two **Sockets** to join them.
_Avoid_: Pin, dowel, male connector

**Socket**:
A recess in a **Cut Face** that receives a **Peg**.
_Avoid_: Hole, female connector

**Connector**:
A **Peg** together with its two **Sockets**.
_Avoid_: Joint

**Clearance**:
The space left between a **Peg** and the wall of its **Socket**, measured on each side.
_Avoid_: Tolerance, offset

**Build Space**:
The largest width, depth and height a printer can print.
_Avoid_: Bed size, print volume
