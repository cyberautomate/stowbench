# Fit to printer

![Fit to printer with one cut across the painted rocket](pictures/fit-to-printer.png)

**What it is for:** cutting a model that is too big for your printer into pieces that each fit.

## Steps

1. Choose **Fit to printer**, then your printer. To add one that isn't listed, open **Add your own printer**, type its name and build space, and press **Keep this printer**.
2. StowBench suggests the fewest flat cuts so that every piece fits, and lists them.
3. Move a cut by dragging its position. **Remove** takes it away, **Add a cut across** adds one, and **Suggest cuts** starts again.
4. Choose **Engrave matching numbers** and **Add connectors** if you want them.
5. Press **Cut to fit**.

## Settings

- **Margin:** taken off each size of the build space, so pieces don't go right to its edge. It starts at 5 mm.
- **Engrave matching numbers:** both faces of each cut get the same number, 0.6 mm deep, so you know which pieces go together. The dot is at the bottom right, so a 6 can't be read as a 9.
- **Add connectors:** uses the peg set in [Connectors](11-connectors.md). A face without room for one gets none.

## Good to know

- A piece may be turned on the plate. StowBench counts it as fitting if it fits any way round.
- Parts in one group are printed together, so a group is checked as one. After cutting, each piece is a group of its own, and the panel says every part fits.
- When a moved cut leaves a piece too big, the panel names it with its size and the model shows it in a red box. You can still cut.

## When something goes wrong

- **The margin leaves no space on this printer:** choose a smaller margin.
- **The model is too big for this printer:** add a cut, or press **Suggest cuts**.
