# How StowBench looks

This page says how the app looks and why, so that new parts of it can look the same. The code is in `crates/app/src/look.rs`.

## The idea

StowBench is a workbench for the files you print. The model is what matters, in the colors of its filaments, so everything around it stays quiet:

- **Grey surfaces.** The panels, boxes and text are greys with no tint. A light and a dark version follow the Windows setting, or the choice under **Settings**.
- **One warm accent**, like the brass of a printer's build plate. It marks the main button of each tool (such as **Cut** or **Arrange**), the chosen tool, and the outlines of print plates. It is not used for anything else, so the eye finds the next step at once.
- **Buttons look like buttons.** Every button has a raised background, an edge and brighter text than the labels around it.
- **Three kinds of text:** bright for values, buttons and titles, grey for labels and explanations, and a dim grey for notes.
- **One font, Inter**, in two weights, which comes with the app. Titles are larger and a little heavier, not bold.
- **Spacing on a grid of 4 pixels.** Rows in a list are close together, groups are further apart.
- **No decoration:** no gradients of color, glows, shadows on panels, signs used as icons, or capital letters for labels. The only gradient is the grey behind the model, lighter at the top.

## The right panel

The panel on the right keeps to what you need now:

1. The name of the file, and its size and number of triangles on one line.
2. The settings of the chosen tool, in a box of their own.
3. The mesh check, on one line with a colored dot when the model is fine, or with its list of problems when it isn't.
4. The filaments and the parts, folded away until you click their title.

How to move around the model is a line at the bottom of the view, with every key when you point at it, next to **Fit to window**.

## Where the rules come from

The rules follow two design guides for software, applied to a tool that people work in for a long time:

- [unslop](https://github.com/heydamir/unslop) by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0: grey surfaces, one accent used rarely, three kinds of text, sentence case, spacing on a grid.
- [impeccable](https://github.com/pbakaus/impeccable) by Paul Bakaus, Apache 2.0: for tools, familiar controls and restraint, color only for actions, choices and states.

## The font

Inter is by the Inter Project Authors and is under the SIL Open Font License 1.1. Its license is in `crates/app/fonts/OFL.txt`, and in the list of licenses that comes with the app.
