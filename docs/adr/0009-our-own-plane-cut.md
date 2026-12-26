# Our own plane cut

StowBench cuts a part with a plane using its own code. The flat face that closes each side is made with `spade`, a pure Rust library for triangulation.

A cut with a flat plane is much simpler than combining two solids. Every new edge lies in one plane, and the cut face is a flat shape with loops for an outline. That needs only two steps: divide the triangles that cross the plane, and fill the loops on the plane with triangles that keep their edges.

## Considered Options

- **Manifold, through manifold3d.** Well tested, and fast. It is C++, so building StowBench would need a C++ compiler and CMake on every computer, including the Windows builds on GitHub. It also needs a perfectly closed solid, and would lose our paint unless we tracked every triangle through it.
- **boolmesh 0.1.9.** Pure Rust, under MPL-2.0. A young library, before version 1.0, with few users when we looked, and it also needs a perfectly closed solid.
- **Our own cut, with spade.** Chosen. The cut is about 550 lines, and we keep every triangle we don't divide, so paint, names and placement carry over without extra work. spade is MIT or Apache-2.0, pure Rust, and widely used.

## Consequences

- A part must be closed where the plane crosses it. A model with holes is sent to Repair first.
- On 2 million triangles a cut takes well under a second, and the triangles that don't cross the plane are copied as they are.
- Connectors (issue 29) need to combine a peg's hole with a part. That is a different job, and the choice of library for it is still open.
