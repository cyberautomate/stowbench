# Paint can divide triangles

Paint is stored separately from the shape, and it can divide one triangle into smaller pieces with different filaments. A flat side may be only two large triangles, so painting whole triangles would make a brush useless there. Slicers already store paint this way, so StowBench has to read it in any case.

## Considered Options

- **Whole triangles only.** Simple, but unusable on flat models, and it would lose detail from slicer files.
- **Cut the real mesh along each stroke.** Smooth edges, but the model gets heavier with every stroke.
- **Divide the paint, not the mesh.** Chosen.

## Consequences

- Every tool that changes the mesh must carry divided paint across, not just one filament per triangle.
- There is a limit to how finely a triangle can be divided, so edges are smooth but not perfect.
