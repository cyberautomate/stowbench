# Prototype: splitting a model by color

*Ticket: [prototype](https://github.com/cyberautomate/stowbench/issues/27). Decision: [what is inside a color split](https://github.com/cyberautomate/stowbench/issues/7).*

Color is only on the surface of a model, so a file never says how deep a color goes. To print each color as its own part, StowBench has to invent the hidden face between them. This prototype tried two ways on five difficult models, to choose which one should be the default. The code was throwaway and is not part of the app.

## The two ways

- **Through cut.** The edge of the color area is one or more closed loops. Each loop gets a "soap film": a surface stretched across it, as smooth and small as possible. The color area plus its films makes one closed part, and the rest of the model plus the same films makes the other. Loops that lie flat in one plane, one inside the other, share one film with holes, such as the outside and inside of the letter O.
- **Inlay.** The color area is copied a set depth inwards, and joined to the original along its edge by a wall. That makes a shell of even thickness, which drops into a matching pocket in the rest of the model.

Both ways keep the whole model: in every test, the volumes of the parts added up to the original exactly.

## The pictures

Each row shows, from left to right: the painted model, the through cut pulled apart, the through cut seen from inside (cut in half), the inlay pulled apart, and the inlay seen from inside. The test models are made of whole painted triangles, so the color edges are slightly ragged, as they are in real painted files.

### A figure with a hat

![Figure with a hat](color-split/hat.png)

Both work. The through cut gives a solid hat that sits on a flat-topped head, which is easy to print and glue. The inlay gives a thin cap over a rounded head, which is harder to print, because the cap's inside is an overhang.

### A plaque with raised letters

![Plaque with raised letters](color-split/letters.png)

The through cut is clearly better. Each letter comes off whole, with a flat bottom, and the plaque is left flat. The holes in B and O come out right, because the loops of each letter share one film.

The inlay **fails**. Copying the surface inwards folds it over itself at the steep, stepped sides of the letters: about 2,000 triangles in each letter cut through others. No inside view could be made. Even without the folds, an inlay shallower than the letters leaves a skin of the plaque color around them.

### A ball with a stripe all the way round

![Ball with a stripe](color-split/stripe.png)

Both make closed parts, but the inlay is better. The through cut turns the stripe into a thick solid disc through the middle of the ball, so most of the colored filament is hidden inside, and the ball comes apart in three pieces. The inlay gives a thin ring that slides over a ball with a groove.

### A small patch across a sharp corner

![Patch across a corner](color-split/corner.png)

The through cut works: the film inside the corner is a smooth curve, and the patch is a solid wedge.

The inlay **fails** in a small way. Where the patch is only one triangle wide at its edge, the wall and the inner copy meet at the same edges, so 26 edges belong to three triangles, and 16 triangles cut through others near the corner. Dividing those triangles first, or making the shell in another way (see below), would fix it.

### A color area with a hole in it

![Ring around a bump](color-split/ring-hole.png)

Both make closed parts. The through cut makes three parts: a bowl-shaped color part, a small cap for the hole, and the base. The inlay makes a ring in a groove, which looks closer to what a person would expect.

## What was learned

- The through cut was correct on all five models once two things were handled: loops in one plane, one inside the other, must share one film (otherwise letters with holes get pieces with no inside), and the film must be laid out flat first and then relaxed, not drawn from the middle, or a hollow outline such as the letter B folds over itself.
- The through cut's weak spot is a color that wraps round a model. It still works, but the color part becomes a large solid with most of its filament hidden.
- The inlay is the better answer for stripes, rings and thin logos on curved surfaces, but copying the surface inwards along the corners' directions is not robust. It folds on stepped or sharp shapes. A sturdier way is to build the shell from a grid of small cubes, as Rebuild already does, which never folds.
- Neither way leaves room between the parts yet. A clearance, like the 0.2 mm planned for pegs, has to be tested with prints.

## Recommendation

Make the **through cut the default**, and offer the **inlay as an option** with a depth to set. StowBench can suggest the inlay when a through cut would make a color part that is mostly hidden, as with the stripe. Build the inlay's shell from a grid of cubes rather than by copying the surface, so that it can't fold.

The owner chose this on 2026-12-27, in [the decision ticket](https://github.com/cyberautomate/stowbench/issues/7).
