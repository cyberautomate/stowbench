# How the tools work

This page explains what each tool does and what happens inside it. Opening, viewing, checking, resizing, repairing, rebuilding, simplifying and saving are built, with undo and redo. So are the Paint and Cut tools. The rest is planned. Each section links to its ticket, which has the full list of what "finished" means.

Where a choice is still open, the section says **Not decided yet** and links to the question. Words such as **Part** and **Cut Face** are defined in the [glossary](../GLOSSARY.md).

## A typical job

1. Open a downloaded STL file.
2. Look at the mesh check. Press **Repair** if it found problems.
3. Set the height you want.
4. Paint the parts that should be another color.
5. Split the model by color and add connectors.
6. Save the parts for your slicer.

All of this happens on one open model. You don't save and reopen between tools.

## What a 3D model is

The files you download do not contain a solid object. They contain its skin: thousands of flat triangles joined at their edges. A slicer works out what is inside by checking which side of the skin each point is on.

That is why holes matter. If the skin has a gap, there is no clear inside, and the print can fail. It is also why cutting a model takes work: cut through a skin and you have two open shells, so StowBench must add a new face to close each one.

## Open and view

*Tickets: [open STL](https://github.com/cyberautomate/stowbench/issues/11), [open OBJ and 3MF](https://github.com/cyberautomate/stowbench/issues/12), [show colors](https://github.com/cyberautomate/stowbench/issues/15), [large models](https://github.com/cyberautomate/stowbench/issues/19)*

**What you do:** press Open, or drop a file on the window. Turn, pan and zoom with the mouse. If the file has more than one part, they are listed by name on the right, under **Parts**, which opens with a click. Clear the box beside a part to hide it.

The tools are listed on the left, the model is in the middle, and the options for the current tool are on the right. The app follows the Windows light or dark setting, and shows sizes in millimetres. Under **Settings** at the bottom left you can choose inches, or a light or dark look that stays the same. The app remembers both choices. How the app looks, and why, is in [the design notes](design.md).

**What happens:**

1. StowBench reads the file and lists its parts.
2. It joins triangles whose corners are in the same place. STL files store every triangle separately, so this step finds out which ones touch.
3. It converts sizes to millimetres. STL and OBJ files do not record a unit, so their numbers are treated as millimetres, and the app says so.
4. It reads the filament list and the colors from a 3MF, if there are any.
5. It runs the [mesh check](#mesh-check) in the background.

**Parts without a name** are named after the file. If two parts have the same name, the second becomes "name (2)".

**Colors:** the filaments are listed on the right, with their numbers, names and colors, in the same order as in the slicer. A model without colors is shown in blue. Very dark filaments look a little lighter than they are, because light would not show their shape otherwise. If some colors can't be read, the app says so and still opens the shape.

**Shapes that are not part of the print:** slicer projects can hold shapes that only guide the slicer, such as support blockers and areas with other settings. StowBench leaves them out and says how many there were.

**Large models:** the target is 2 million triangles, about a 100 MB STL file, on an ordinary laptop with built-in graphics and 8 GB of memory. A model that size should open in under 5 seconds and turn smoothly. Larger models still open, with a warning. [The speed page](speed.md) has the results, and explains how to test your own computer.

**Slow work:** opening, checking and saving happen in the background, so you can keep using the window. Each shows how far it is. **Cancel** stops opening or saving, and **Skip** stops the mesh check. If you cancel opening, the model that was open stays. If you cancel saving, no copy is left behind, and a file you were replacing stays as it was.

**When there is not enough memory:** before opening, checking or saving a model, StowBench asks Windows for the memory it expects to need. If Windows says no, the app explains that and nothing is lost. It can't catch every case. If other programs use up the memory halfway, or the graphics card runs out, the app may still have to close.

**If a file can't be opened:** the app says what is wrong and what to try next, such as downloading the file again. Whatever was open before stays open.

**In the 3D view:**

| To | Mouse | Keyboard |
|---|---|---|
| Turn | Drag | Arrow keys |
| Move | Drag with the right button, or hold Shift and drag | Shift and arrow keys |
| Zoom | Wheel | + and - |
| See the whole model again | **Fit to window** | Home |

Click the view, or reach it with Tab, before using the keyboard. The outside of a model has the color of its filament, or is blue if it has none. If you see an orange-red that is not one of the filaments, you are looking at the inside through a hole, or at a face that points the wrong way.

## Save a copy

*Tickets: [save](https://github.com/cyberautomate/stowbench/issues/13), [save colors](https://github.com/cyberautomate/stowbench/issues/16)*

**What you do:** press **Save a copy**, or Ctrl+S. Choose a format, and for 3MF choose which slicer it is for. Then choose a folder and a name.

**What happens:**

1. StowBench lists anything the chosen format cannot hold.
2. It writes to a temporary file in the same folder. Then it opens that file and checks that every triangle is where it should be, with the right color.
3. Only then does it give the file its final name. If something goes wrong, such as a full disk, any file already there is untouched and the temporary file is removed.

The app suggests a new file name, so your original stays as it was, and it stays open. Hidden parts are saved too. It replaces an existing file only after you confirm.

A 3MF keeps the shape, part names, positions and colors, but not the slicer's print settings. See [what StowBench keeps in a 3MF](file-formats.md#what-stowbench-keeps-in-a-3mf).

**Your printer:** slicers only show the colors of a file that also names a printer. If the model came from Bambu Studio or OrcaSlicer, the copy names the same printer. Otherwise the slicer starts with a general one, and you choose your own there. The app says when this happens.

## Unsaved changes

*Ticket: [ask before changes are lost](https://github.com/cyberautomate/stowbench/issues/40)*

**What you do:** if you close StowBench or open another file, and your changes are not saved in a copy, the app asks first. **Save a copy** saves and then goes on. **Don't save** goes on without your changes. **Cancel** leaves everything as it was.

**What happens:** StowBench remembers which step was last in a file. That is the model as you opened it, or the last copy you saved. If the model is at any other step, there is something to lose. So nothing is asked if you changed nothing, or if you went back with **Undo**. If you save and then undo, the model is different from your copy again, so the app asks.

If a copy is still being saved, the app waits for it. If saving fails or you cancel it, the app stays open with your changes. While another file is opening, the open model can't be changed, because it is about to be replaced.

## Resize

*Ticket: [resize, with undo](https://github.com/cyberautomate/stowbench/issues/14)*

**What you do:** choose **Resize** on the left. Type an exact width, depth or height, or a percentage. The new size is shown under the boxes. Press **Resize**, or Enter, to apply it.

You can add the unit yourself, such as `80mm` or `3in`. Without one, the app uses the unit chosen under **Settings**. Both `12.5` and `12,5` work.

**What happens:**

1. StowBench works out how much larger or smaller the model must become. The three directions stay in proportion, unless you clear **Keep proportions**. Then each can change by itself.
2. It refuses sizes that make no sense, such as zero, a negative number or a word, and says what to type instead. The largest size is 1,000,000 mm (1 km), and the smallest is 0.001 mm.
3. The whole model changes around the middle of its underside, so it stays where it stands. Hidden parts change too, and parts keep their places beside each other.

Paint grows and shrinks with the model. The original file is not changed until you save over it.

## Undo and redo

*Ticket: [resize, with undo](https://github.com/cyberautomate/stowbench/issues/14)*

**What you do:** press **Undo** or Ctrl+Z to go back one step, and **Redo** or Ctrl+Y to go forward again. Point at a button to see which change it would undo.

**What happens:** StowBench remembers the model as it was before every change, for as long as the model is open. Going back restores it exactly, and does not calculate it again. A new change after an undo replaces the steps you went back over. Opening another file starts a new list. While you type in a box, Ctrl+Z undoes your typing instead.

Every other tool will use the same list.

## Mesh check

*Ticket: [report mesh problems](https://github.com/cyberautomate/stowbench/issues/17)*

**What you do:** nothing. It runs when you open a model, and you can keep working while it does, or press **Skip**. The result is on the right. It says **Ready to print** or **May not print correctly**, and lists what was found.

Click a problem to see where it is. The view moves there, and the spot is marked in pink, also if something is in front of it. If there are more places, **Previous** and **Next** go through them. Click the problem again to remove the mark. To try it, open `samples/problems.stl`, which has one of each.

| Problem | What it means | Why it matters |
|---|---|---|
| Hole | Triangles are missing | The slicer cannot tell inside from outside |
| Flipped face | A triangle faces inward | Areas may print hollow or disappear |
| Shared edge | More than two faces meet at one edge | It is unclear which faces belong together |
| Empty face | A triangle has no area | It adds nothing, and can confuse other steps |
| Loose piece | A section does not touch the rest | It may be intentional, or a speck that prints in mid-air |

A model with only empty faces or loose pieces is still **Ready to print**, because they rarely spoil a print.

**What happens:**

1. StowBench finds out which triangles touch. Corners in the same place count as one. So do the two sides of a gap narrower than a hundred-thousandth of the part's size, which is about a thousandth of a millimetre for a 10 cm model. Many programs leave gaps like that when they round numbers, and no printer can show them.
2. It looks at every edge. In a closed skin, each edge has exactly two triangles. An edge with one is the rim of a hole, and an edge with more than two is a shared edge. The app follows each rim around to count the holes.
3. It goes from each triangle to its neighbours, and notes which of them face the other way. The ones that face inward are flipped. If the skin around a hollow space faces the hollow, that is correct, so it is not reported.
4. It lists triangles with no area.
5. It counts the pieces that don't touch each other, not even at a corner. The largest is the main one and the others are loose. Hollow spaces don't count as pieces.

**What it can't tell you:** it doesn't notice walls that are too thin, or pieces that pass through each other. Slicers usually handle the second one well.

## Repair and Rebuild

*Tickets: [repair](https://github.com/cyberautomate/stowbench/issues/20), [rebuild](https://github.com/cyberautomate/stowbench/issues/21)*

### Repair

**What you do:** choose **Repair** on the left and press the **Repair** button on the right. The app then lists what it changed, and says how many problems are left. One **Undo** takes all of it back. To try it, open `samples/problems.stl`.

Loose pieces stay, because they can be meant to be there. The panel lists them with their sizes. Click a size to see the piece, and check the box in front of it to remove it with the next repair. **Choose tiny ones** checks every piece smaller than 1 mm in all directions.

**What happens:** Repair only makes small fixes, close to where a problem is.

1. It joins corners at the rim of a hole that almost meet. They have to be closer than a ten-thousandth of the part's size, which is about a hundredth of a millimetre for a 10 cm model.
2. It removes extra faces: triangles that are there twice, walls inside the model where two solid parts touch, and small sheets that stick out of the surface or hang on by a corner. A sheet has to be less than 1% of the surface. Larger ones stay, because you would miss them.
3. It removes empty faces. If such a face lies between two others, those are joined.
4. It turns flipped faces the right way.
5. It closes holes with new triangles. It looks for the way with the smallest area, so a hole in a flat side becomes flat again. On a curved surface, a large hole gets a fairly flat patch. A new triangle has the color of the surface beside it.
6. It looks again, because fixing one thing can uncover another.

Everything else stays exactly as it was, including the colors.

**What it can't repair:** some problems don't have one right answer. Examples are two solid parts that touch along a single edge, a flat sheet without thickness, and a hole whose rim doesn't go all the way around. These stay in the mesh check, so you can see where they are. Many slicers handle a shared edge well.

### Rebuild

Rebuild is for models too damaged for Repair. It doesn't fix the old surface, but wraps a new one around the model.

**What you do:** choose **Rebuild** on the left. Type the size of the smallest detail you want to keep, and press **Rebuild**. The panel says beforehand about how many triangles the result will have. Afterward, switch between **Before** and **After** to compare them. One **Undo** brings the old model back. To try it, open `samples/problems.stl`.

If the model has several parts, only the ones with problems are chosen at first. The others would lose detail for nothing. Check or clear any of them.

**What happens:**

1. It repairs the model first, as described above, because the direction of a face says which side is the inside.
2. It divides the space around the model into cubes, half as large as the smallest detail.
3. It decides for every corner of a cube whether that is inside the model. In a closed model, that is a matter of counting: going up from the corner, how often do you leave the model, and how often do you enter it? Near a hole there is no clear answer. There, a corner is inside if the surface covers more than half of the view from it, looking in all directions. That puts the new surface smoothly across the hole.
4. Each cube that is partly inside gets one point. It is put where the old surfaces in that cube meet, so flat sides stay flat and sharp edges stay sharp.
5. It joins the points of neighbouring cubes with triangles. The way they are joined always gives a closed surface.
6. It gives each new triangle the color of the nearest spot on the old surface.

**What to expect:**

- **Details smaller than the size you chose become softer or disappear.** That includes thin walls and small text. A gap that narrow may close.
- **The result often has more triangles than before,** because flat sides are divided too. Half the detail size gives about four times as many triangles.
- **Solids that overlap or touch become one.** Hollow spaces inside a solid stay.
- **Lines between colors get small steps,** about as large as a cube.
- **Stray triangles can leave small loose pieces behind.** Repair lists those, so you can remove them.
- **A flat sheet without thickness has no inside,** so nothing would be left of it. The app says so and leaves the model as it was.

If the result would have more than 20 million triangles, or needs more memory than is free, the app says so before it starts.

## Simplify

*Ticket: [simplify](https://github.com/cyberautomate/stowbench/issues/22)*

Simplify makes a model lighter, so that slicers handle it more easily. It helps most after a rebuild, or with models from a 3D scanner.

**What you do:** choose **Simplify** on the left, and then one of two ways to say how far to go:

- **Largest change** is how far the surface may move, in millimetres or inches. StowBench leaves out as many triangles as it can within that. This is the best choice if the shape matters most.
- **Share to keep** is a percentage of the triangles. This is useful if a program can't handle more than a certain number.

Press **Preview**. The model doesn't change yet: you see the simpler one, with its number of triangles and the largest distance that the surface has moved. Switch between **Before** and **After** to compare them. Then press **Apply**, or **Discard** to go back. After applying, **Undo** still brings the old model back.

**What happens:**

1. StowBench looks for the edge between two points that matters least, and pulls those two points together into one. The triangles beside that edge disappear. Then it takes the next edge, and so on.
2. To know what matters, every point remembers the flat surfaces that it used to be on. In a flat area a point can move without leaving them, so flat areas lose their triangles first. At a sharp edge it can't.
3. A step is skipped if it would make a hole, fold the surface over, or make it touch itself. That is why a closed model stays closed.
4. With **Largest change**, StowBench also keeps track of where every old point ended up, and skips a step that would move the surface too far.
5. At the end it measures the distance between the old and the new surface, in both directions. If that is more than you allowed, it starts again and is more careful.

**Colors:** a line between two colors is treated like a sharp edge. It can get simpler too, but only within the same largest change. Where paint divides a triangle into smaller pieces, such as at the edge of a brush stroke, that triangle stays exactly as it is.

**What to expect:**

- The distance is measured at the points, at the middle of edges and at the middle of triangles. In between, it can be slightly more.
- With a very small share, small details disappear. The preview shows the distance, so you can judge that before you apply it.
- Each part of a model is simplified by itself, and all parts are included.
- Large models take a while: about 10 seconds for 2 million triangles to half, and up to a minute for a largest change. You can cancel it.

## Paint

*Tickets: [palette and fill](https://github.com/cyberautomate/stowbench/issues/23), [brush](https://github.com/cyberautomate/stowbench/issues/24), [sharp edges and height](https://github.com/cyberautomate/stowbench/issues/25)*

**What you do:** choose **Paint** on the left, choose a filament and a way to paint on the right. Then click the model, drag on it with the brush, or choose the heights of a band.

| Way to paint | What it colors | Good for |
|---|---|---|
| Fill the connected area | Everything around the spot that has the same color now | Changing an area that is already painted, or one loose piece |
| Fill the whole part | The part, whatever colors it has | Models with several parts, and starting again |
| Brush | Wherever you drag | Eyes, spots and corrections |
| Fill up to sharp edges | Everything around the spot, up to where the surface bends sharply | Letters, panels, buttons and a whole hull |
| Band between two heights | Everything between two levels, in all parts | Stripes, and printers that change filament by layer |

### The palette

The palette is the list of filaments that you print with. The numbers are the ones that your slicer shows.

- **A model without colors**, such as an STL file, has no palette yet. **Add filaments** gives it two: the whole model gets the first, and you paint with the second.
- **Color** and **Name** change the chosen filament everywhere it is used.
- **Remove** takes it off the list, and the filaments after it move up one number. If the model uses it, StowBench asks which filament takes its place.

Every fill, band, brush stroke and change to the palette is one step for **Undo**. Dragging through many colors counts as one step.

**Good to know:** a filament name that you type is kept in a 3MF for "Another program". Bambu Studio, OrcaSlicer and PrusaSlicer show the names of their own filament profiles instead. The save window says so.

### The brush

- **Size** is how wide the brush is on the model, from 0.2 to 100 mm. Zooming in doesn't change it. Use the slider, or hold **Shift** and turn the mouse wheel.
- **A ring** on the model shows what the brush would touch.
- **To turn the model**, drag with the right mouse button. Add **Shift** to move it. Dragging with the left button also works if you start beside the model.
- **A stroke**, from pressing the mouse button to letting go, is one step for **Undo**.
- **A large model** needs a moment before you can paint: about 2 seconds for 2 million triangles. The panel shows how far it is.

The brush colors only the side that you can see, and only what is connected to the spot under the mouse. So it doesn't go through a thin wall, or onto something behind the model's edge.

**Good to know:** color is always on the outside of a surface. The backs of surfaces, which you see through a hole or where a face is flipped, are shown in one reddish color and can't be brushed. **Repair** closes holes and turns most flipped faces around.

### Sharp edges

**Angle** says how sharp an edge must be to stop the fill, from 1 to 90 degrees. Point at the model to see the area in the filament's color, and click to paint it. Moving the mouse away shows the model as it is.

- **A small angle** stops at gentle bends too, such as the flat sides of a box with rounded corners.
- **A large angle** goes over everything but the sharpest edges. At 90 degrees it goes round the corners of a box.
- The fill covers whatever colors are inside the area, and colors whole triangles. It needs the same moment to get ready as the brush.

### Height band

**Top** and **Bottom** are heights above the bottom of the model, in millimetres or inches. Drag the sliders or type a number. The model shows the band at once, in the filament's color, and **Paint the band** paints it. The band goes through all parts, and divides triangles at its edges, so the edge is straight even on a large flat side.

### How it works

Paint is stored separately from the shape, so painting never changes the model's form.

A click is a straight line from your eye into the model. StowBench finds the first triangle that the line goes through, in the parts that you can see. From there the fill goes from triangle to triangle across the edges that they share, and stops where the color is different. It doesn't jump to another part, or to a loose piece that only looks connected. A fill up to sharp edges goes the same way, but compares the direction of each two triangles instead of their color.

A flat wall may be only two large triangles. Paint can divide a triangle into smaller pieces, so a brush stroke has a smooth edge even there. A fill follows those pieces exactly. Only the paint is divided. The triangles that make the shape stay the same.

The brush is a ball that rolls along your stroke. From the triangle under the mouse, StowBench goes to its neighbors for as long as they touch the ball and face you. A triangle that is completely inside gets the color as a whole. One that is partly inside is divided into four, and the pieces at the edge are divided again, until they are about a tenth of the brush's radius. The smallest pieces are between 0.05 and 0.25 mm, because a printer can't follow anything finer. Pieces with the same color are joined again. A band divides triangles at its edges in the same way, into pieces of 0.05 mm, which is thinner than a layer. *([Why paint works this way](adr/0005-paint-can-divide-triangles.md))*

## Cut

*Ticket: [cut with a flat plane](https://github.com/cyberautomate/stowbench/issues/26)*

**What you do:** choose **Cut** on the left. A see-through blue plane appears through the middle of the model, with an arrow that shows which way it faces. On the right:

- **X**, **Y** and **Z** stand the plane up facing left and right, stand it up facing front and back, or lay it flat. Each one puts the plane back in the middle, with no tilt.
- **Tilt** and **Tilt across** lean the plane up to 80 degrees in two directions.
- **Position** moves the plane along its arrow, in millimetres or inches.

Press **Cut**. Every part that is shown and crosses the plane becomes two parts. The part on the arrow's side comes first, and gets " (1)" after its name; the other gets " (2)". Hidden parts and parts the plane misses stay as they are, so you can hide a part to keep it whole. If the plane misses every part that is shown, StowBench says so and the button can't be pressed. Undo puts the parts back together.

After a cut, the **Parts** list on the right has a box to show or hide each part. Hide one to see the cut face of the other. Click a name to change it, then type the new name and press Enter. Parts can be cut again, one at a time or together.

**Saving the parts:** **Save a copy** saves all the parts in one file. To save one part alone, hide the others and tick **Save only the parts that are shown** in the save window. Do that once for each part. An STL or OBJ file has no parts, so all the parts saved in one are joined in a single mesh; a 3MF keeps them apart, with their names.

**What happens:**

1. StowBench works in each part's own space, so a part that is stretched or mirrored is cut in the right place.
2. Each triangle that crosses the plane is divided along it, into a triangle on one side and a triangle and a four-sided piece, made of two triangles, on the other. A corner that lies on the plane, within a millionth of the part's size, counts as exactly on it, so no thin slivers are made.
3. The triangles are sorted into two parts, one for each side.
4. The cut leaves a hole in each part, in the shape of the plane's outline through it. The outline can have several loops: a ring cut across has an outer loop and an inner one. StowBench fills these loops with a flat cut face, using a triangulation that keeps every loop's edges (the `spade` library). Holes inside the outline, such as the middle of the ring, stay open.
5. Paint on the outside is kept. A triangle that was divided gets its pieces' colors again; very fine paint is redrawn into pieces of 0.05 mm. The cut face gets the part's own filament, so it can be painted afterwards like any other surface.
6. Both parts are checked again. Pieces of the model that are not connected to anything, such as a railing cut off at both ends, may appear as loose pieces; they are part of the model and print as they are.

The model must be closed first. A model with holes, flipped triangles or edges shared by more than two triangles is sent to Repair, because its cut face can't be worked out. On 2 million triangles a cut takes well under a second. *([Why our own cut](adr/0009-our-own-plane-cut.md))*

Later tools build on the cut: connectors put pegs in the cut faces of two partner parts.

## Split by color

*Tickets: [prototype](https://github.com/cyberautomate/stowbench/issues/27), [split by color](https://github.com/cyberautomate/stowbench/issues/28), [the decision](https://github.com/cyberautomate/stowbench/issues/7)*

**What you do:** choose **Split by color**. Click a color area on the model to split off only that area, or press **Split every color**. Every part that is shown and painted is split. You get one closed part per color to print separately and put together. A printer that uses one color at a time can make a multicolor model this way. The split is one step that **Undo** takes back.

**What happens:** color is only on the skin, so nothing in the file says how deep it goes. StowBench has to invent the hidden face between two parts. There are two ways, and you choose under **Inside**:

- **Through cut** (the default): a smooth face is stretched across the edge of the color, a bit like a soap film across a wire loop. Every color becomes solid. This suits hats, raised letters, and a color on the end of a part.
- **Inlay**, with a depth you set (1 mm to start): the colored skin is made as thick as the depth, and walls join its inner side to the edge. The color becomes a piece of even thickness that drops into a pocket in the rest. This suits colors on flat or hollow surfaces, such as a deck or the inside of a cup.

Where one way can't close an area, StowBench tries the other. A through cut across a flat painted floor would be as thin as paper, so that area gets an inlay. An inlay deeper than the part would come out of the other side, so that area gets a through cut. An area that neither way can close keeps its paint on the main part, and the panel says so in orange. Try the other way, a smaller depth, or merging small patches.

**Before you split:** StowBench looks at the model in the background.

- **Patches too small to print.** A patch smaller than 1 mm² is about two lines of a 0.4 mm nozzle wide, so it would print as a blob. The panel says how many there are. **Give them the color around them first** (on unless you turn it off) gives each one the color it shares the longest edge with, before the split.
- **Colors that a through cut would hide.** For a band or stripe round a part, a through cut makes a thick disc right through the middle, so most of that filament is hidden inside. StowBench points out such colors and offers **Use an inlay**. It finds them by comparing the face across each color's edges with the color itself: a face larger by half again means the color would be mostly hidden.

**What you get:** in **Split every color**, the color that covers most stays as the main part and keeps the part's name. Each other color comes off as one part named after the part and the filament, such as "Benchy filament 2 (PLA Red)". Smaller colors come off first, so a small detail is cut from the whole model. All areas of one color come off together, so the loops round a ring can share one face. A color made of separate areas, such as a deck and a roof, is one part with separate pieces, which the mesh check lists as loose pieces. The main part stays painted where an area couldn't be split. A model with holes is not split: repair it first.

**How it works:**

1. The paint pieces of each triangle become real triangles, welded where their corners meet. Where two triangles are divided differently, the corners of one lie on the side of the other, so those sides are divided too until the surface is closed.
2. The triangles are grouped into areas of one color by flood fill, and small patches are merged.
3. For each area, the loops along its edge are found by turning round each corner through the area.
4. **Through cut:** loops that lie nearly flat in one plane, one inside another, share one face with holes. Each face is laid flat, filled with triangles (the `spade` library's constrained triangulation, with points on a grid inside), and then only the height above the flat layout is smoothed, so the triangles can't fold over each other. Where a painted edge steps straight up a wall, as round a vase made of long thin triangles, its points land on each other or turn back when laid flat. Then the face is built across a straightened copy of the loop instead: the loop is smoothed along its length eight times, moved half a side length into the face, and points closer than that are left out. A strip of triangles joins the loop to its copy. Only the face's own points move; the model keeps its own.
5. **Inlay:** an area that faces mostly one way, such as a deck, is copied straight along that way, which gives straight walls that are easy to print. If that copy would cross something, or the area faces many ways, as a band round a box does, the inner side is built from a grid of small cubes, as Rebuild does. The cubes are a third of the depth across, and only those near the area are looked at. Each corner is measured for how far it is from the outside of the part, and the inner side lies where that distance equals the depth, under the painted part of the outside. Each cube that the inner side passes through gets one point, and the four cubes round each side of a cube that it crosses make a square, so the inner side can't fold, however jagged or sharp the outside is. A strip of triangles joins the edge of the area to the edge of the inner side, going on each time along the edge whose next point is nearer. At sharp outside corners, the inner side is a little rounded. *(Code: `split/shell.rs`)*
6. The new piece is checked before it is kept. It must have a volume, not be thinner on average than 0.05 mm, leave a volume behind, and its new faces must not cross the rest of the model or each other. Crossings right beside the edge of the color, within twice the length of its sides, are allowed, because a jagged painted edge bends there by less than a piece of paint.

**Limits:** the cubes can't be smaller than about a three-thousandth of the area's size across, so a very large area with a small depth gets a rougher inner side, and one that would be rougher than 0.7 of the depth is cut through instead. A part thinner than twice the depth has no room for an inlay there, which the check finds.

## Connectors

*Tickets: [add connectors](https://github.com/cyberautomate/stowbench/issues/29), [why loose pegs](https://github.com/cyberautomate/stowbench/issues/8), [how holes are made](adr/0010-connector-holes-on-flat-faces.md)*

**What you do:** cut the model first. Then choose **Connectors**. StowBench lists the faces of two parts that lie on each other, such as the two faces of the cut, largest first. Choose the peg's shape and size, then either press **Choose places**, or hide one of the two parts and click on its face. Clicking a place again takes it away. Press **Add connectors**. It is one step that **Undo** takes back.

**What happens:** StowBench cuts a hole at each place in both faces, so the holes line up exactly, and adds one peg for each hole as a part of its own. The pegs stand in a row beside the model, ready to print on their ends.

- **Shapes:** round, triangle, or rectangle. A triangle or a rectangle can't turn in its hole.
- **Sizes:** the width (across a round peg, along a side of a triangle, or the short side of a rectangle), the length of a rectangle, and the hole depth. The peg is twice as long as one hole is deep, less the clearance at both ends, so it doesn't bottom out.
- **Clearance:** the hole is larger than the peg by this much on each side, because printed plastic is never exact. It starts at 0.2 mm.
- **Clearance test:** **Save a clearance test piece…** saves a small plate with five holes for the peg, with clearances of 0.1, 0.15, 0.2, 0.25 and 0.3 mm, from the corner that is cut off. Print it with the peg, and use the tightest hole the peg slides into.

Pegs are loose, not built into a part. Parts are usually printed resting on the cut face, and a pin sticking out of it would get in the way.

**Choosing places:** StowBench lays both faces flat and looks at a grid of spots where they overlap. For each spot it measures the room: how far it is to the nearest edge of either face. A peg needs its own size plus 1 mm of wall. One peg goes where there is most room. With more pegs, they spread out as far from each other as they can. Each place is tried before it is offered, so a place over a thin part of the model is passed over. If no place works, the panel says so.

**What is refused**, with a message that says why:

- A hole too near the edge of its face, or off it. At least 1 mm of wall is left round each hole.
- A hole that would come out of the part somewhere else, because the part is thinner than the hole is deep.
- Two holes that overlap.

**How it works:**

1. **Finding the faces.** For each part, triangles that lie in one plane are grouped by their plane, rounded. Planes that rounding split are joined again. Faces of two parts on the same plane, facing opposite ways, that overlap by at least 4 mm² make a pair. Hidden parts count too, so a face can be clicked with its partner hidden.
2. **Cutting a hole.** The triangles on the face are taken out, and the face is filled again with `spade`'s constrained triangulation, with the outline of the face and the outline of each hole as edges that must stay. Triangles inside a hole are left out. Walls go down from each side of the hole's outline to a copy of it at the hole's depth, and a floor closes it. A round hole has 48 sides.
3. **Checking.** The walls and floor must not cross any other triangle of the part, and the middle of the floor must be inside the part as it was: a line from it crosses the old surface an odd number of times.
4. Every triangle that is not on the face is kept as it was, with its paint. The new triangles have the part's own filament.

A part that is placed with a scale still gets holes of the right size: the hole is made in the model's millimetres and then moved into the part.

## Fit to printer

*Ticket: [split a large model to fit](https://github.com/cyberautomate/stowbench/issues/30)*

**What you do:** choose **Fit to printer**, then your printer. StowBench suggests cuts at once. Move a cut by dragging its position, take one away, or add one across X, Y or Z. **Suggest cuts** starts again. Choose whether to engrave numbers and add connectors, then press **Cut to fit**. It is one step that **Undo** takes back.

**What happens:**

1. **The space.** The printer's build space, less the margin (5 mm off each size to start), is the space each piece must fit in. A piece may be turned on the plate, so it fits if its sizes, smallest to largest, are no more than the space's sizes, smallest to largest.
2. **What needs cutting.** A slicer keeps the parts of a group together, so StowBench looks at each group as a whole. Only the parts of groups that don't fit are cut. If every group fits, the panel says so and nothing is cut. That is also what you see after cutting, because each piece becomes a group of its own.
3. **Suggested cuts.** The cuts are flat and square to the axes. For each of the six ways a piece can be turned on the printer, StowBench counts how many pieces are needed along each axis: the model's size divided by the space's size, rounded up. The way with the fewest pieces wins, then the one with the fewest cuts, then the one that keeps the model's up as the printer's up. The pieces along an axis are all the same size.
4. **Checking the pieces.** Whenever a cut moves, StowBench measures each piece again: the parts of one group between the same cuts, by the triangles inside them, cut off at the cuts. A piece that is too big is named in the panel with its size and drawn with a red box. You can still cut, but that piece won't fit.
5. **Cutting.** Each cut is made with the [plane cut](#cut), one after another. Pieces are named after their part, such as "Dragon piece 1".
6. **Connectors.** If chosen, each pair of faces that a cut leaves gets pegs, two on a large face and one on a small one, placed the way **Choose places** in Connectors places them, with the peg set in Connectors. A face without room gets none.
7. **Numbers.** If chosen, both faces of each cut get the same number, 0.6 mm deep, so you know which pieces go together. Numbers count from one end of the model to the other. They are drawn with seven straight strokes, like a digital clock, and end in a dot at the bottom right, so a 6 can't be read as an upside-down 9. Each number reads the right way when you look at its face from outside, with up being the model's up, or its back for a face that lies flat. It goes where the face has most room once the pegs are in, from 5 mm to 12 mm tall. A face too small for a 5 mm number gets none. The strokes are cut like connector holes, so nothing changes beyond the face.

**Printers:** these come with the app, with the build space their makers give on their own pages (checked on 2026-12-27). For a printer with two nozzles, it is the space both reach.

| Printer | Across × front to back × up (mm) |
|---|---|
| Bambu Lab A1 mini | 180 × 180 × 180 |
| Bambu Lab A1 | 256 × 256 × 256 |
| Bambu Lab P1S, P1P, X1 Carbon | 256 × 256 × 256 |
| Bambu Lab H2D (both nozzles) | 325 × 320 × 325 |
| Creality Ender-3 V3 SE | 220 × 220 × 250 |
| Creality K1C | 220 × 220 × 250 |
| Creality K1 Max | 300 × 300 × 300 |
| Elegoo Neptune 4 Pro | 225 × 225 × 265 |
| Prusa MINI+ | 180 × 180 × 180 |
| Prusa MK4S | 250 × 210 × 220 |
| Prusa CORE One | 250 × 220 × 270 |
| Prusa CORE One L | 300 × 300 × 330 |
| Prusa XL | 360 × 360 × 360 |

Under **Add your own printer**, type a name and the three sizes, and press **Keep this printer**. Your printers, and the one you chose last, are kept in the app's settings file. Printer sizes come with the app, because it never downloads anything.

## Arrange on print plates

*Tickets: [spec](https://github.com/cyberautomate/stowbench/issues/61), [pack parts onto plates](https://github.com/cyberautomate/stowbench/issues/62), [move parts by hand](https://github.com/cyberautomate/stowbench/issues/64)*

**What you do:** choose **Arrange**, then your printer (the same list as Fit to printer). Set the gap, and choose **Each filament on its own plates** and **Lay flat** if you want them. Press **Arrange**. Only the shown parts are arranged. It is one step that **Undo** takes back.

**What happens:**

1. **What moves together.** The parts of one group move as one, keeping their places beside each other. With **Each filament on its own plates**, the parts of a group that share a filament move as one, so a split model's colors go to different plates. Each of those then becomes a group of its own, because a slicer keeps the parts of a group on one plate.
2. **Lay flat.** If chosen, each of these is first turned onto its largest flat face: the largest set of triangles in one plane with the whole of it on one side, so it can rest there. A face smaller than 1% of the surface doesn't count, so a round or rippled part stays as it is.
3. **The outline from above.** Each is seen from above on a grid of small squares: 256 across the plate's longer side, so a square is 0.7 mm on a 180 mm plate and 1.4 mm on a 360 mm one. Its triangles are drawn on a grid twice as fine, which is then turned and laid on the grid of squares. A square that the outline touches at all counts as filled, and the outline is grown by half the gap all round, so two outlines that don't overlap are at least the gap apart. The plate is likewise made smaller by half the gap, so nothing comes closer than the gap to its edge. This is done for 24 turns round the vertical, 15° apart, and turns that give the same outline are dropped.
4. **Packing.** The largest outlines are placed first, so small parts fill what is left. With the color option, all of one filament is placed before the next, on plates of its own. Every plate remembers, for each column of squares, how high it is filled. An outline drops onto that, like a piece in a falling block game: it stops where the bottom of one of its columns rests on the filled height. StowBench tries every column and every turn on the first plate with room, and picks the spot where the top of the outline ends up lowest, then the one furthest to the left. If no plate has room, a new plate starts. An L-shape can drop into the corner of another, but nothing goes into a ring or under an overhang.
5. **Placing.** Each part is turned, moved so its outline is at its spot, and lowered so the lowest point of its group is on the plate.
6. **Too big.** Something taller than the printer, or wider than the plate in every turn, is listed in the panel and stays where it was.

The plates sit side by side along X, with a fifth of a plate between them, as Bambu Studio draws them. The model remembers their size and number, and the view draws their outlines with numbers. Which plate a part is on follows from where it sits: the plate under the middle of its group, seen from above.

**Moving parts by hand** (*ticket: [move parts by hand](https://github.com/cyberautomate/stowbench/issues/64)*):

- **Picking up.** Pressing the left button on a part and dragging picks up its group. The spot under the mouse is found by following the line from the eye through the mouse to the first triangle it meets. The group then follows the mouse on the level of that spot, so the spot stays under the mouse however the view is turned. Its outline from above, the smallest shape with no dents round its points, is drawn where it would land. When the mouse is let go, the group moves by that much along the plates and keeps its height. Dropped just past the last plate, it adds a plate.
- **Turning.** **Turn left** and **Turn right** turn the chosen group 15° round the vertical, through the middle of its box.
- **Red outlines.** A group is outlined in red if its box isn't wholly on the plate under its middle, or if it overlaps another group. Overlaps are looked for only between groups whose boxes overlap: their triangles are drawn from above on a grid of 512 squares across the plate's longer side, and two groups that share a square overlap. So parts closer than one square, about half a millimetre on a 256 mm plate, count as touching.
- **Remembered.** The model remembers which groups were moved by hand. With **Keep parts I moved where they are**, Arrange leaves them in place: each fills the columns of squares it covers, from the front of its plate up to its back, grown by half the gap, and the other parts drop in beside or behind them. A change that adds or takes away parts, such as a cut, forgets the list. It is not saved in the file.
- **Undo.** Each move or turn is one step.
- **The view** keeps the plates still on the screen after a move, even though the middle of the model has moved.

**Saving the plates** (*ticket: [save plates for each slicer](https://github.com/cyberautomate/stowbench/issues/63)*):

- **Bambu Studio and OrcaSlicer** put their plates in a square grid: as many columns as the square root of the count, rounded up, filled row by row, with each row a plate and a fifth further towards the front. StowBench moves each group to the same spot on that plate in the grid, and lists the plates in `Metadata/model_settings.config`. They count the plates from that list, and put each part on the plate under it.
- **PrusaSlicer 2.9** and later reads the beds of a project side by side, a fifth of a bed apart, which is how StowBench lays them out, so nothing moves. It shows at most nine beds. It then lays them out in its own grid.
- **One file for each plate** saves each plate's parts in a file of their own, moved onto the first plate. Parts that are on no plate are left out, and the save window says so.
- StowBench also writes a small file of its own, `Metadata/StowBench_plates.config`, with the size and number of plates and their layout. Slicers ignore it. When StowBench opens the file again, it reads it and moves the groups back into a row, so the plates are the same. See [file formats](file-formats.md).

The layouts come from the slicers' published source: `PartPlate.cpp` in Bambu Studio and `MultipleBeds.cpp` in PrusaSlicer 2.9.

**Speed:** 500 parts, with 2 million triangles in all, are arranged in about 2 seconds. See [speed](speed.md).

## Add text

*Tickets: [spec](https://github.com/cyberautomate/stowbench/issues/67), [raised and engraved text](https://github.com/cyberautomate/stowbench/issues/68)*

**What you do:** choose **Edit**, type the text, choose a font and a letter height, and **Raised** or **Engraved**. Click a flat face, drag the outline where you want it, and press **Add text**. It is one step that **Undo** takes back.

**What happens:**

1. **Letters.** The font file is read with skrifa, the font reader that the app's window library already uses. Each letter's outline is a set of closed loops of straight lines and curves. Curves are cut into straight pieces that stay within half a percent of the letter height of the curve. Letters follow each other by the width the font gives them; pairs such as AV are not moved closer. Capital letters are made the height you ask for, from the font's capital height. Each line is centered, and lines follow each other by the font's line spacing.
2. **Filling.** A spot is inside a letter if a line from it crosses the loops an odd number of times, so the middle of an o stays open. Loops that cross each other are refused, because then this rule gives the wrong answer: some fonts draw a letter from pieces that overlap. The area inside is cut into triangles by a constrained Delaunay triangulation (from the spade library, which Connectors already uses) that keeps every loop as an edge.
3. **On the face.** The clicked spot and the way its triangle faces give a plane. Up on the face is the way up the model, or towards the back when the face lies flat; across is at right angles to both. **Turn** turns these round the face's direction.
4. **Raised** text is a solid: the filled letters at the bottom and top, and a wall along every loop. It starts 0.2 mm inside the face and stands up by the height asked for, so the slicer joins it to the model. Every corner of its loops must lie on a triangle of the clicked face, or it is refused. It becomes a new part in the model's group, with the filament chosen.
5. **Engraved** text is cut into the face the same way as connector holes: the face is filled again with the letters left out, and each letter gets walls and a floor at the depth asked for. The walls face into the letter, and islands such as the middle of an o keep their top. The letters must stay clear of the face's edge by the thinnest wall that connectors allow, and the floor must be inside the part. See [connector holes on flat faces](adr/0010-connector-holes-on-flat-faces.md).

## Add shapes

*Tickets: [spec](https://github.com/cyberautomate/stowbench/issues/67), [simple shapes](https://github.com/cyberautomate/stowbench/issues/69)*

**What you do:** choose **Edit**, then **Shape**. Choose a box, cylinder, cone or sphere and its size, click a flat face or choose **Alone on the plate**, and press **Add shape**. It is one step that **Undo** takes back.

**What happens:**

1. **The shape.** Every shape is made by turning an outline round a middle line: a cylinder is a rectangle turned round, a cone a triangle, a sphere a half circle. A box is a cylinder of four sides, stretched to the width and depth asked for. The ends are closed with a point on the middle line, so the part is always closed. Round shapes get enough sides that none is more than 0.01 mm from a true circle, from 16 to 256 round.
2. **On a face.** The plane of the clicked face is found the same way as for text, and the shape stands on it, pointing straight out. It starts 0.2 mm inside the face so the slicer joins it. Where the shape meets the face (its base, or the small circle where a ball goes into it) must lie wholly on the clicked face, checked the same way as raised text. It becomes a new part in the model's group, with the filament chosen or the part's.
3. **Alone.** The shape stands on the plate at the height of the model's lowest point, 5 mm to the right of the model (the gap Arrange leaves), level with its middle from front to back. It becomes a new part in a new group named after the shape.
4. **Before it is added,** the app draws the shape as lines: loops at its base and top, and lines up its sides.

## Cut holes

*Tickets: [spec](https://github.com/cyberautomate/stowbench/issues/67), [holes](https://github.com/cyberautomate/stowbench/issues/70)*

**What you do:** choose **Edit**, then **Hole**. Choose round or square and the size, all the way through or a depth, click a flat face, drag the outline where you want it, and press **Cut hole**. It is one step that **Undo** takes back.

**What happens:**

1. **The outline.** A round hole is a circle of enough sides to stay within 0.01 mm of it, as for shapes; a square is four corners. It is laid on the face with the same across and up as text, turned by **Turn**.
2. **To a depth,** the hole is cut the same way as connector holes and engraved text: the face is filled again with the hole left out, and the hole gets walls and a floor. The same checks apply: a wall of plastic round it, and nothing of the part in the way.
3. **All the way through,** a line from the middle of the hole goes straight into the part until it meets the surface. That surface must be flat and face the other way, or the hole is refused. Both faces are filled again with the hole left out, and walls join the two outlines, with no floor. The walls may not cross the rest of the part.
4. The code that finds a flat face and fills it again with holes left out is shared by connectors, engraved text and holes. See [connector holes on flat faces](adr/0010-connector-holes-on-flat-faces.md).
