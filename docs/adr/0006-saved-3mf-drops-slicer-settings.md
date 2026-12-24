# A saved 3MF drops slicer settings

A 3MF saved by StowBench keeps the shape, part names, positions, painted colors and filaments. It leaves out print settings, plates, painted supports and seams, and preview pictures. Those describe the model as it was, and often stop matching once it is cut or resized. The app lists what will be left out before it saves.

## Considered Options

- **Copy all slicer data through.** Keeps more, but can produce files whose settings refer to parts that no longer exist.
- **Keep slicer data when the shape has not changed.** A possible later improvement.
- **Keep only shape and color, and say so.** Chosen.

## Consequences

- People choose their print settings again in the slicer.
- For Bambu Studio and OrcaSlicer, the names of the printer, the print profile and the build plate are kept, but no settings. [They don't show colors without a printer](0008-colors-need-the-name-bambu-studio.md).
- The save window must ask which slicer the file is for, because slicers store paint in different ways.
