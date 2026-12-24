# Product overview

## Who StowBench is for

StowBench is for hobbyists with filament 3D printers. Some have printers that change colors automatically, and many have printers that use one color at a time. Both should be able to take a downloaded model and make it ready to print.

You should not need to know CAD or how a 3D file works inside.

## What problem it solves

A downloaded model may have holes, be the wrong size, be too big for the printer, or need several colors. Fixing that often means moving between programs or uploading the file to a website. Colors and details get lost on the way, and private designs leave your computer.

StowBench puts those jobs in one app. You open a file once, use the tools you need, and save a copy for your slicer.

## What it promises

1. **Your files stay with you.** The app never uses the internet. See [Privacy](privacy.md).
2. **It is free and open.** Anyone can use it, read how it works and change it.
3. **It tells you what it did.** Repairs list what changed. Saving lists what a format cannot hold.
4. **You can go back.** Every change can be undone while the model is open.
5. **It uses plain words.** Problems are explained by what they mean for your print.

## What comes when

| Step | You will be able to | Status |
|---|---|---|
| [1. Open, check, resize and save](https://github.com/cyberautomate/stowbench/milestone/1) | Open the three file types, see colors, find problems, change the size and save a copy | Planned |
| [2. Repair and paint](https://github.com/cyberautomate/stowbench/milestone/2) | Fix problems, make heavy models lighter and paint in several colors | Planned |
| [3. Split and connect](https://github.com/cyberautomate/stowbench/milestone/3) | Cut models by plane, by color or to fit your printer, and join the parts with pegs | Planned. Ends with the first public release |
| [Later](https://github.com/cyberautomate/stowbench/issues/33) | Assemble parts, arrange print plates, and add text and shapes | Not yet specified |

## What it will not do

- It does not slice models or control printers. Your slicer still does that.
- It does not edit CAD files such as STEP.
- It has no accounts, cloud storage or online features.
- The first release is for 64-bit Windows 10 and 11 only, is in English, and has no tools made for resin printers.

## How you will get it

StowBench will be on GitHub as an installer and as a zip that runs without installing. The source code becomes public when step 1 works.

The first release will not be signed, so Windows will show a warning when you run it. Free signing for open source projects requires a release to exist first. Each download will have a checksum, which lets you confirm that the file is the one we published. *([More about this choice](https://github.com/cyberautomate/stowbench/issues/10))*
