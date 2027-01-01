# Add shapes

![A cylinder and a ball standing on a block, and the outline of a second ball beside it, before it is added](pictures/add-shape.png)

**What it is for:** adding a simple shape to a model, such as a peg, a foot, a knob or a stand, or a shape of its own to print beside it.

## Steps

1. Choose **Edit**, then **Shape** at the top of the panel.
2. Choose **Box**, **Cylinder**, **Cone** or **Sphere**, and its size.
3. Click a flat face of the model to stand the shape on it. Or choose **Alone on the plate** to put it beside the model.
4. The shape is drawn as an outline. Drag it to move it along the face, or click another face. Set **Turn** to turn it.
5. Press **Add shape**.

## Settings

- **Box:** **Width** and **Depth** across the face, and **Height** up from it.
- **Cylinder** and **Cone:** the **Diameter** of the round base, and the **Height**. A cone comes to a point.
- **Sphere:** the **Diameter** of the ball.
- **Where:** **On a face** stands the shape on the face you click, pointing straight out of it. **Alone on the plate** puts it on the plate, 5 mm to the right of the model.
- **Turn:** turns the shape round, anticlockwise seen from above the face.
- **Filament:** if the model has colors, the shape can have one of its own. On a face it takes the part's filament unless you choose one.

## Good to know

- A shape on a face is a new part, in the same group as the model, so slicers keep it in place. It goes 0.2 mm into the face, so the slicer joins it to the model. A ball therefore stands 0.2 mm lower than its diameter.
- A shape alone on the plate is a new group, which slicers treat as a model of its own. **Arrange** can then move it.
- Round shapes are made of enough flat sides that no side is more than 0.01 mm from a true circle.
- Adding a shape is one step, which **Undo** takes back.
- Only flat faces can take a shape for now.

## When something goes wrong

- **It doesn't fit on the flat face that you clicked:** the base of the shape must stand wholly on one flat face. Make it smaller, turn it, or click further in.
- **The size must be more than zero:** every size needs a number above zero.

See [Messages and what to do](17-messages.md) for every message.
