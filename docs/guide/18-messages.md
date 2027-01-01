# Messages and what to do

Every message StowBench can show is listed here, with what it means and what to try. In the app, N stands for a number and … for a name.

## Opening a file

**The file is not there. It may have been moved or renamed.**
Find the file again with **Open file…**.

**Windows did not allow StowBench to read this file. Check that you have permission to open it.**
The file belongs to another user, or is protected. Copy it to your own folder first.

**There is not enough free memory to open this file. Close some other programs and try again.**
The model is very large for this computer.

**The file could not be read. (…)**
Windows reported another problem, named in brackets. Try copying the file to another folder.

**StowBench can't open this type of file. It opens STL, OBJ and 3MF files.**
Export the model from its program as one of those.

**The file is empty. Try downloading or exporting it again.**
The download or export didn't finish.

**The file is incomplete. It should have N triangles, but only N are there. Try downloading or exporting it again.**
The file was cut short, often by a download that stopped.

**The file is incomplete. It stops before the end of the model. Try downloading or exporting it again.**
As above.

**The contents don't match the type in the file name. Try downloading or exporting it again.**
For example, a file named .stl that holds something else.

**The file is damaged. Line N is not what this type of file should have there. Try downloading or exporting it again.**
A text STL or OBJ file has a broken line.

**The file is damaged. Triangle N has a corner whose position is not a usable number. Try exporting it again.**
The program that made the file wrote a broken number.

**The file has no shape in it. Check that something was selected when it was exported.**
The file has no triangles.

**The model is made with a 3MF feature that StowBench doesn't know. Try exporting it as an STL file.**
Some programs store shapes in ways StowBench doesn't read yet.

**The model is too large for StowBench to open.**
The model has more triangles than StowBench can hold. Simplify it in another program first.

**The file is damaged. The piece called … inside it can't be read. Try downloading or exporting it again.**
A 3MF file is a zip archive, and one of the files inside it is broken.

**The file is incomplete. The piece called … should be inside it, but is not there. Try downloading or exporting it again.**
A 3MF file is missing one of its files.

**The file is locked with a password. Save a copy without a password, and open that.**

**The file would unpack to an unreasonable size. It may be damaged, or made to cause harm, so StowBench stopped.**
StowBench refuses archives that grow far beyond their size, to protect your computer.

**Opening was cancelled.**

**Could not open …**
The heading above any of these messages, with the file's name.

**Something went wrong inside StowBench while opening this file. The file has not been changed.**
A fault in StowBench. A crash report may have been saved, which helps the project fix it.

**This model has more detail than your graphics card can show. Use another program to simplify it first.**

**This is a very large model, with more than N triangles. It may turn slowly, and changes and saving take longer.**
Only a warning. [Simplify](07-simplify.md) can make the model lighter.

## Notes about a file

**This type of file doesn't record a unit, so sizes are read as millimetres.**
STL and OBJ files have no unit. If the model is 25 times too small, it was made in inches: resize it to 2540 %.

**1 shape that only guides the slicer, such as a support blocker, is not shown.**

**N shapes that only guide the slicer, such as support blockers, are not shown.**
They are kept out of the model, and out of a saved copy.

**This file uses a feature that StowBench doesn't know. The model may be incomplete.**

**Some of the colors in this file can't be read, so parts of the model may show the wrong color.**

**The colors in this file blend into each other. StowBench shows one color for each triangle.**

## The mesh check

**Looking for problems…** The check is running. **Skip** stops it.

**The check was skipped.** Press **Check the mesh** to run it again.

**There is not enough free memory to check this model. Close some other programs and try again.**

**The check stopped unexpectedly. The model may be damaged.**
Try [Repair](05-check-and-repair.md), or [Rebuild](06-rebuild.md).

The problems it finds, such as holes and flipped faces, are explained in [Mesh check and Repair](05-check-and-repair.md).

**N problems are left that can't be repaired automatically. Click them in the mesh check to see where, or try Rebuild.**
(Or "1 problem is left … Click it".) See [Rebuild](06-rebuild.md).

## Typing a number

**Type a number, such as 80 or 12.5.**

**The comma can mean two things here. Type 1250 for a thousand and more, or 1.25 for a little over one.**

**Type a number that is more than zero.**

**Type less than 100.**
A share to keep in Simplify must be less than 100 %.

## Changing the model

**Could not change the model** is the heading above any of these.

**The size must be more than zero.**

**The model would be more than a kilometre long. Choose a smaller size.**

**The model would be thinner than a thousandth of a millimetre. Choose a larger size.**

**This would give far too many triangles. Choose a larger detail size.**
From [Rebuild](06-rebuild.md).

**Nothing would be left of one of the parts, because it encloses no space or is thinner than the detail size. Choose a smaller detail size, or leave that part out.**
From [Rebuild](06-rebuild.md).

**There is not enough free memory for this. Close some other programs and try again.**

**This was cancelled.**

**The plane doesn't go through the model. Move it, and try again.**
From [Cut](09-cut.md).

**The model has holes or other problems where it would be cut. Repair it first, and try again.**
From [Cut](09-cut.md) and [Fit to printer](12-fit-to-printer.md).

**There is only one color here, so there is nothing to split.**
From [Split by color](10-split-by-color.md).

**The colors can't be divided this way here: the face between them would come out of the model or be paper thin. A color on a flat or hollow surface needs an inlay, and a color that wraps right round needs the through cut. Try the other way, or a smaller inlay depth.**
From [Split by color](10-split-by-color.md).

**The model has holes or other problems, so its colors can't be closed. Repair it first, and try again.**
From [Split by color](10-split-by-color.md).

**These parts have no flat faces that lie on each other here, so there is nowhere for a connector. Connectors go on the two faces of a cut.**
From [Connectors](11-connectors.md).

**A hole would be too near the edge of the face, or off it. Move it further in, or choose a smaller peg.**

**A hole would come out of the part somewhere else, because the part is too thin there. Choose a shorter peg, or move the hole.**

**Two holes would overlap. Move them further apart.**

**This file isn't a font that StowBench can read.**
From [Add text](14-add-text.md). Choose another font.

**There are no letters to add. Type some text.**
From [Add text](14-add-text.md).

**The letters of this font are drawn from pieces that overlap, which StowBench can't fill yet. Try another font.**
From [Add text](14-add-text.md). Some fonts build a letter from pieces that cross each other. Inter, which comes with StowBench, doesn't.

**It doesn't fit on the flat face that you clicked. Make it smaller, turn it, or move it further in.**
From [Add text](14-add-text.md), [Add shapes](15-add-shapes.md) or [Cut holes](16-cut-holes.md). Raised text, the base of a shape, or a hole must be on one flat face.

**The engraving would be too near the edge of the face. Make the text smaller, or move it further in.**
From [Add text](14-add-text.md). Engraving keeps a wall at least as thick as a connector's between the letters and the edge.

**The engraving would come out of the part somewhere else, because the part is too thin there. Choose a smaller depth.**
From [Add text](14-add-text.md).

**The hole would be too near the edge of the face, or off it. Make it smaller, or move it further in.**
From [Cut holes](16-cut-holes.md). A hole keeps a wall of plastic round it, as connector holes do.

**The hole would come out of the part somewhere else, because the part is too thin there. Choose a smaller depth, or make it go all the way through.**
From [Cut holes](16-cut-holes.md). Something inside the part, or a slope on the other side, is in the way at that depth.

**A hole all the way through must come out on a flat face straight opposite the one you clicked, and there isn't one. Choose a depth instead.**
From [Cut holes](16-cut-holes.md). The face where the hole comes out must be flat and face the opposite way, such as the bottom of a block under its top.

**Something went wrong inside StowBench. The model has not been changed.**
A fault in StowBench. Your model is as it was.

**The new model would have more detail than your graphics card can show. Choose settings that give fewer triangles.**

## In the tool panels

**… isn't a font that StowBench can read.** From [Add text](14-add-text.md): the file chosen is not a font. Choose a `.ttf` or `.otf` file.

**… couldn't be read: …** From [Add text](14-add-text.md): the font file couldn't be opened, for the reason given.

**There is nothing to repair.** The model is already fine.

**The mesh check has to finish first.** Wait for it, or press **Check the mesh**.

**Nothing could be repaired.** Try [Rebuild](06-rebuild.md).

**Choose at least one part.** Rebuild needs a part to work on.

**That is a lot. The model may turn slowly afterward.** Rebuild would give many triangles. Choose a larger detail size.

**Nothing can be left out with this setting.** Simplify: allow a larger change, or a smaller share.

**The brush can't be used on this model yet, because getting it ready was stopped or needs more memory.** Press **Try again**.

**The model has holes or other problems, so it can't be cut cleanly. Repair it first.** Press **Go to Repair**.

**The plane doesn't go through any part that is shown.** Move the plane, or show the part.

**Every part shown has one color, so there is nothing to split. Paint the model first, or open a painted 3MF file.**

**The model has holes or other problems, so its colors can't be closed. Repair it first.**

**Some areas couldn't be split, so they are still painted on a part. Try the other way, a smaller depth, or merge small patches.**

**No flat faces of two parts lie on each other. Cut the model first with the Cut tool, or show both parts.**

**No place on these faces has room for a peg of this size and depth. Choose a smaller peg or a shallower hole.**

**The margin leaves no space on this printer. Choose a smaller margin.**

**The model is too big for this printer. Add a cut, or press Suggest cuts.**

**Piece N is N × N × N mm, too big for this printer.** A cut you moved leaves this piece too big. Move it back, add a cut, or press **Suggest cuts**.

**N parts are too big for this printer, however they are turned, and stay where they are.** Arrange lists them below. Press **Cut them to fit…** to cut them with [Fit to printer](12-fit-to-printer.md), choose a larger printer, or turn on **Lay flat** if they stand on end.

## Saving

**Could not save …** is the heading above any of these.

**The disk is full. Free some space, or save the copy somewhere else.**

**The folder is not there. It may have been moved, or its drive may be disconnected.**

**This drive can't be written to. Save the copy somewhere else.**

**There is not enough free memory to save this model. Close some other programs and try again.**

**Windows did not allow StowBench to save here. The file may be open in another program, or the folder may be protected. Close the other program, or save the copy somewhere else.**

**The copy could not be written. (…)**
Windows reported another problem, named in brackets.

**There is already a file with this name. Save again and choose another name. With one file for each plate, that is a file named after the one you chose with a plate number.**

**StowBench checked the copy and found that it does not match the model, so it was not kept. Try another type of file.**
StowBench opens every copy again to check it. This one came back different, so your old file, if any, is untouched.

**Saving was cancelled.**

**Something went wrong inside StowBench while saving. If there was already a file with this name, it has not been changed.**

## Starting and faults

**StowBench could not start its 3D view. Updating your graphics driver may help.**

**StowBench has a fault and has to close. Your original file has not been changed.**

**StowBench has a fault, but can stay open. Save a copy of your work to be safe.**
Both offer **Show folder** with a crash report. It holds no model, only what went wrong. You can attach it to an issue on the project page.

**A crash report could not be saved.**

**The speed test could not finish.**
From About, Speed test. It doesn't affect your model.
