# Mesh check and Repair

![A rocket with a hole, and the Repair tool](pictures/repair.png)

**What it is for:** finding problems that make a model print wrongly, and fixing them.

## The mesh check

Every model is checked when it opens and after every change. **Ready to print** means no serious problems. **May not print correctly** lists them. Click a problem to see where it is, and use **Previous** and **Next** to go through them.

- **Holes:** triangles are missing. The slicer can't tell inside from outside, so it may leave gaps or fill the wrong areas.
- **Flipped faces:** the surface faces inward. That area may print hollow or disappear.
- **Shared edges:** more than two faces meet at one edge. The slicer has to guess which ones belong together.
- **Empty faces:** triangles with no area. They don't change the print, but can confuse other programs. These are rarely a problem.
- **Loose pieces:** pieces not joined to the largest one. That can be on purpose, but a stray speck may print in mid-air. These are rarely a problem.

## Repair

1. Choose **Repair**. The mesh check has to finish first.
2. Choose which loose pieces to remove, if any. **Choose tiny ones** picks those less than 1 mm in every direction.
3. Press **Repair**. StowBench closes holes, turns flipped faces the right way, and removes empty and extra faces. Colors stay as they are.
4. The panel lists what changed. Anything left that can't be repaired is shown in the mesh check. Try [Rebuild](06-rebuild.md) for that.

## When something goes wrong

- **There is nothing to repair:** the model is already fine.
- **Nothing could be repaired:** the problems are too tangled. Use [Rebuild](06-rebuild.md).
