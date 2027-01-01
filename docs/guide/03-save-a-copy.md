# Save a copy

![The Save a copy window](pictures/save-a-copy.png)

**What it is for:** saving your changes in a new file for your slicer.

## Steps

1. Press **Save a copy…** (Ctrl+S).
2. Choose the type of file:
   - **3MF (recommended)** keeps the colors, the part names and where each part sits.
   - **STL** keeps only the shape, as one or more surfaces. Most programs can open it.
   - **OBJ** keeps the shape and the part names.
3. For a 3MF, choose the slicer you will open it in. StowBench writes the colors the way that slicer reads them.
4. Press **Choose where to save…** and pick a name. StowBench suggests your file's name with "copy" after it.

## Good to know

- StowBench writes the copy, opens it again and checks that it matches the model before it gives it its name. If anything goes wrong, a file that was already there stays as it was.
- The window lists what the copy won't have, such as the colors in an STL file, or slicer settings from the file you opened.
- Hidden parts are saved too, unless you choose **Save only the parts that are shown**.
- A model arranged on more than one plate keeps its plates in a 3MF for Bambu Studio, OrcaSlicer or PrusaSlicer. **One file for each plate** saves each plate in a file of its own instead, named after the file you choose with the plate number. See [Arrange on print plates](13-arrange.md).
- If you change a model and then close StowBench or open another file, it asks whether to save your changes first.
