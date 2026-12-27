# Connector holes on flat faces, with our own code

StowBench cuts connector holes with its own code, the same way as the plane cut ([ADR 0009](0009-our-own-plane-cut.md)). It does not use a library that combines any two solids.

A connector hole always starts on a flat face, such as the face of a cut, and goes straight into the part. So the face is filled with triangles again, with the hole's outline left out (by `spade`, as for the cut), and walls and a floor close the hole. Nothing else of the part changes. Before a hole is kept, StowBench checks that its walls and floor cross no other triangle of the part, and that its floor is inside the part. A hole that would come out somewhere else is refused.

## Considered Options

- **A library that combines solids, such as Manifold (C++) or boolmesh (pure Rust).** It could also serve later tools such as assembly and mesh editing. Manifold needs a C++ compiler and CMake on every computer that builds StowBench. The pure Rust options are young. Both need a perfectly closed solid, and would lose paint unless every triangle was tracked through them.
- **Our own holes on flat faces.** Chosen. Connectors only go on flat faces, so this covers the whole first release, stays pure Rust, and keeps every triangle that isn't on the face, with its paint.

## Consequences

- Connectors go only on flat faces that lie on each other. StowBench finds them in any file, also parts cut by another app, by looking for flat faces of two parts on the same plane, facing opposite ways.
- A hole on a curved surface, or a peg built into a part, would need more work later. If assembly or mesh editing need to combine solids in general, that choice is made again then.
- Decided on 2026-12-27 while building [issue 29](https://github.com/cyberautomate/stowbench/issues/29). The project's coordinator chose it on the owner's behalf, as an easy choice to change later.
