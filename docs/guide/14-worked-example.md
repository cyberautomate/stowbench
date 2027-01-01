# Worked example: a two-color rocket on a small printer

![The rocket after Split by color and Fit to printer: two white pieces, the red nose, and two pegs](pictures/example-pieces.png)

This example takes a model from a downloaded STL file to printed parts in two colors that fit together. The rocket is 29 cm tall, too tall for a printer with 18 cm of build space, such as a Bambu Lab A1 mini or a Prusa MINI+. It works the same with a model you downloaded yourself.

You need StowBench, a slicer, white and red filament, and a little glue that works on your plastic, such as superglue.

## 1. Open the model

Press **Open the example rocket** in this guide, or open [example/rocket.stl](example/rocket.stl) with **Open file…**. For your own model, download an STL file and open it the same way.

Look at the **Mesh check**. It should say **Ready to print**. If it lists holes or other problems, choose **Repair** and press **Repair** first. See [Mesh check and Repair](05-check-and-repair.md).

## 2. Paint the nose red

1. Choose **Paint**, and press **Add filaments**. Filament 1 covers the whole rocket. Click its color and choose white. Click filament 2 and choose red.
2. Choose **Band between two heights**. Set **Bottom** to 200 mm and **Top** to 290 mm, and press **Paint the band**. The nose is red.

## 3. Split the colors into parts

1. Choose **Split by color**, and keep **Through cut**.
2. Press **Split every color**. The rocket is now a white body and a red nose, each a closed part. The **Parts** list on the right shows both.

## 4. Cut it to fit the printer

1. Choose **Fit to printer**, and choose your printer. For the Bambu Lab A1 mini, StowBench suggests one cut across Z, at 145 mm. The panel says **2 pieces. Every piece fits.**
2. Keep **Engrave matching numbers** and **Add connectors** ticked. The pegs are 5 mm round pegs, unless you changed them in Connectors.
3. Press **Cut to fit**. The white body becomes two pieces with a hole in each cut face and the number 1 beside it. Two pegs stand beside the rocket.

The red nose doesn't cross the cut, so it stays whole. It is in one group with the top white piece, because they sit together.

## 5. Save a copy

1. Press **Save a copy…**, keep **3MF (recommended)**, and choose your slicer.
2. Press **Choose where to save…** and save the file.

## 6. Print

1. Open the copy in your slicer. Each piece is its own object, and the slicer shows the white and red filaments.
2. Print the white pieces in white and the nose in red, one color at a time. Stand the bottom piece on its base, and the top piece on its cut face. Stand the nose on its flat bottom, and the pegs on their ends.
3. If you don't know your clearance yet, print the clearance test from [Connectors](11-connectors.md) first.

## 7. Put it together

1. Push the pegs into the holes of one white piece. Find its partner by the matching number, and push it on. The pegs should slide in with a light push. If they are loose, add a drop of glue. If they are too tight, use a larger clearance next time.
2. Glue the red nose on top of the white body.

Your rocket is printed in two colors on a printer that was too small for it.
