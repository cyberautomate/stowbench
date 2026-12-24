# StowBench is one app with tools inside it

StowBench is called a suite, but it is one Windows app in which each tool is a mode, not a set of separate programs. Most jobs use several tools on one model, and separate programs would mean saving and reopening between them.

## Considered Options

- **A small program for each tool.** Easier to build and release one at a time, but colors and other details can be lost at every save, and undo stops at each program's edge.
- **One app.** Chosen.

## Consequences

- All tools share one open model, one undo history and one way of saving.
- The engine is kept separate from the window, so that the tools can still be tested and reused by themselves.
