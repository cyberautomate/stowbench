# A saved 3MF drops slicer settings

A 3MF saved by StowBench keeps the shape, part names, positions, painted colors and filaments. It leaves out print settings, plates, painted supports and seams, and preview pictures. Those describe the model as it was, and often stop matching once it is cut or resized. The app lists what will be left out before it saves.

## Considered Options

- **Copy all slicer data through.** Keeps more, but can produce files whose settings refer to parts that no longer exist.
- **Keep slicer data when the shape has not changed.** A possible later improvement.
- **Keep only shape and color, and say so.** Chosen.

## Consequences

- People choose their print settings again in the slicer.
- The save window must ask which slicer the file is for, because slicers store paint in different ways.
