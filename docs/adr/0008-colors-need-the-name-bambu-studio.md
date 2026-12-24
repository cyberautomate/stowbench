# A colored 3MF for Bambu Studio carries its name

When a model has colors and is saved for Bambu Studio or OrcaSlicer, the file says that Bambu Studio made it. Bambu Studio decides by that name whether a 3MF is a project. For any other name, it keeps the paint but shows it in whatever filaments are loaded, so the colors are wrong. A comment in the file says that StowBench saved it.

## Considered Options

- **Use our own name.** Correct, but the colors are wrong.
- **Use the standard way to store colors.** New versions of Bambu Studio read it, and ask how to match the colors. It can't divide a triangle, so painted edges would become jagged.
- **Say that Bambu Studio made the file.** Chosen. OrcaSlicer does the same in its own files.

## Consequences

- A project must also name a printer, a print profile and filament profiles. We keep the names from the original file and leave out the settings, so the slicer uses its own.
- If someone made their own profile, we name the standard one it is based on. Without its settings, their own would be changed.
- If the model didn't come from Bambu Studio or OrcaSlicer, we name a Bambu Lab P1S with PLA. People choose their own printer in the slicer.
- A project is not moved to the middle of the bed when it opens, so StowBench does that when it saves.
- A model without colors keeps our own name, and opens with the printer that is already chosen.
