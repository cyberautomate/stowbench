# Our own 3MF reader

StowBench reads 3MF files with its own code, on top of two small libraries: `zip` for the archive and `quick-xml` for the text inside. We tried the two Rust libraries for 3MF first, on projects saved by PrusaSlicer 2.7.2 and on a file laid out the way Bambu Studio does it. Neither could open all of them.

## Considered Options

- **lib3mf 0.1.7.** Opened none of the test files. It stops when a file mentions a preview picture that is not there, which PrusaSlicer's files did, and when it meets a slicer's own additions, such as painted colors.
- **threemf2 0.6.0.** Opened the Bambu-style file, but none of the PrusaSlicer ones.
- **Our own reader.** Chosen. It skips what it does not need, so an unusual file still opens.

## Consequences

- We must keep up with changes in the slicers ourselves.
- Part names, helper shapes and paint are stored in each slicer's own way, so we would have needed our own code for those with any library.
- We control the limits that protect against harmful files, and the wording when something is wrong.
