# Add text

![The word Hello placed on the top of a block, drawn as an outline before it is added](pictures/add-text.png)

**What it is for:** putting a name, a label or a number on a model, raised from a flat face or engraved into it.

## Steps

1. Choose **Edit**.
2. Type the text. Press Enter for a second line.
3. Choose a font, the letter height, and **Raised** or **Engraved**.
4. Click a flat face of the model. The text is drawn there as an outline.
5. Drag the outline to move it along the face, or click another face. Set **Turn** to turn it.
6. Press **Add text**.

## Settings

- **Font:** Inter, which comes with StowBench, or any font on your computer. **Choose a font file…** opens Windows' Fonts folder. Files ending in `.ttf`, `.otf` or `.ttc` work.
- **Letter height:** how tall capital letters are. Small letters and the tails of letters such as g and y go by the font.
- **Raised** text stands up from the face by the **Height** you set. It also goes 0.2 mm into the face, so the slicer joins it to the model. It is a new part, in the same group as the model, so it can have a **Filament** of its own.
- **Engraved** text is cut into the face by the **Depth** you set.
- **Turn:** turns the text on the face, anticlockwise seen from outside it.

## Good to know

- Text reads upright: on a side, the tops of the letters point up the model. On a face that lies flat, they point towards the back.
- Each line is centered, and the text is centered where you click.
- The inside of letters such as o, a and B stays open.
- Adding text is one step, which **Undo** takes back.
- Raised text is one part with a piece for each letter, so the mesh check lists loose pieces. They are meant to be there. Don't remove them with **Repair**.
- Letters are not moved closer for pairs such as AV, as some programs do.
- Only flat faces can take text for now.

## When something goes wrong

- **It doesn't fit on the flat face that you clicked:** raised text must stand wholly on one flat face. Make it smaller, turn it, or click further in.
- **The engraving would be too near the edge of the face:** leave more room round it.
- **The engraving would come out of the part somewhere else:** the part is thinner than the depth there. Choose a smaller depth.
- **The letters of this font are drawn from pieces that overlap:** some fonts build a letter from pieces that cross. Try another font.

See [Messages and what to do](17-messages.md) for every message.
