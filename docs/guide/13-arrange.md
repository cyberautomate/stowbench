# Arrange on print plates

![The split and cut rocket arranged on plates, one filament to a plate](pictures/arrange.png)

**What it is for:** laying parts out on your printer's plates before you print, with as many plates as they need. It is most useful after [Split by color](10-split-by-color.md) or [Fit to printer](12-fit-to-printer.md), which make many parts.

## Steps

1. Hide any parts you don't want arranged. Only the shown parts are arranged.
2. Choose **Arrange**, then your printer. It is the same list as in Fit to printer, with any printers you added.
3. Set the **Gap**, and choose **Each filament on its own plates** and **Lay flat** if you want them.
4. Press **Arrange**. The plates are drawn under the parts, numbered from the left.

## Move parts by hand

After arranging, you can move parts yourself.

![The nose cone chosen with its outline, and a part hanging off the front of plate 1 outlined in red](pictures/arrange-by-hand.png)

- **Drag a part** with the left mouse button to move it along the plate, or onto another plate. Its outline follows the mouse, and turns red where it would hang off a plate. Drop it just past the last plate to start a new plate.
- **Click a part** to choose it, then press **Turn left** or **Turn right** to turn it 15° round the vertical.
- The whole group moves together, as it does in Arrange.
- A part that overlaps another, or hangs off its plate, is outlined in red, and the panel says how many there are. The save window warns about them too, because they would print that way.
- Each move or turn is one step, which **Undo** takes back.
- To arrange again round the parts you moved, leave **Keep parts I moved where they are** on, and press **Arrange**. The other parts are laid out beside them or behind them. Turn it off to arrange everything afresh.
- Dragging with Shift held, or with the right button, still moves the view.

## Settings

- **Gap:** the space between parts, and between a part and the edge of its plate. It starts at 5 mm.
- **Each filament on its own plates:** on to start with. Each plate then holds parts of one filament, for a printer that prints one color at a time. Parts of one group that have different filaments go to different plates. Turn it off to pack all colors together, for a printer that can change filament.
- **Keep parts I moved where they are:** shown once you have moved a part by hand. On to start with.
- **Lay flat:** turns each part onto its largest flat face before arranging, so it rests on it. A part with no flat face it can rest on, such as a ball, stays as it is.

## Good to know

- Parts may be turned round the vertical, in steps of 15°, so they fit better. They never change shape or size.
- Parts in one group stay together, in the same places beside each other. A group rests on its lowest point. With **Each filament on its own plates**, the colors of a group go to different plates, and each becomes a group of its own, because a slicer keeps a group on one plate.
- StowBench looks at each part's outline from above, not just its box, so an L-shaped part can fit into the corner of another. It doesn't put a small part inside a ring or under an overhang.
- Arranging is one step, which **Undo** takes back.
- A 3MF saved for **Bambu Studio or OrcaSlicer** opens there with the same plates and the same parts on each. A 3MF for **PrusaSlicer 2.9** or later opens with the parts on the same beds, up to nine. StowBench opens its own saved files with the same plates.
- For another program, or a slicer that shows one plate, choose **One file for each plate** when you save. Each file has only the parts of one plate, and is named after the file you choose with the plate number, such as "Dragon plate 2.3mf".
- Choose the same printer in the slicer as in Arrange. Slicers place their plates by the size of their own printer.

## When something goes wrong

- **A part is outlined in red:** it overlaps another part, or part of it is off its plate. Drag it somewhere free, or press **Arrange**. Parts closer than about half a millimetre can count as touching.
- **Parts are too big for this printer, however they are turned:** the panel names them, and they stay where they are. **Cut them to fit…** opens [Fit to printer](12-fit-to-printer.md).
