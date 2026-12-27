# Connectors

![The Connectors tool with two places chosen on the cut rocket](pictures/connectors.png)

**What it is for:** adding matching holes to two faces that lie on each other, such as the two faces of a cut, and pegs that join them. The pegs are parts of their own, ready to print.

## Steps

1. Cut the model first. See [Cut](09-cut.md).
2. Choose **Connectors**. Under **Faces**, StowBench lists the faces of two parts that lie on each other, largest first.
3. Set the peg:
   - **Round**, **Triangle** or **Rectangle**. A triangle or a rectangle can't turn in its hole.
   - **Width**, **Length** (for a rectangle) and **Hole depth**. The peg is twice the hole depth, less the clearance at each end.
   - **Clearance:** the gap between the peg and its hole, on each side. It starts at 0.2 mm.
4. Choose the places: set **Pegs** and press **Choose places**, or hide one of the two parts and click on the face of the other. Click a place again to take it away.
5. Press **Add connectors**. Both parts get the holes, and the pegs stand beside the model.

## Finding your clearance

Press **Save a clearance test piece…**. It is a small plate with five holes, from 0.1 mm to 0.3 mm clearance, starting at the corner that is cut off, and one peg. Print it, and use the tightest hole the peg slides into.

## When something goes wrong

- **No flat faces of two parts lie on each other:** cut the model first, or show both parts.
- **No place has room for a peg:** choose a smaller peg or a shallower hole.
- A hole too near the edge, holes that overlap, or a hole that would come out of the part somewhere else are refused with a message. Move the place, or choose a smaller peg.
