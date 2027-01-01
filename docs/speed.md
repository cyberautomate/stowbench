# Speed

StowBench promises to handle models of up to 2 million triangles smoothly on an ordinary laptop with built-in graphics and 8 GB of memory. That is about a 100 MB STL file. *([Why this target](https://github.com/cyberautomate/stowbench/issues/9))*

| What | Goal |
|---|---|
| Opening | Less than 5 seconds |
| Turning the model | At least 30 frames a second |
| Everything else | The window keeps working, and slow jobs can be cancelled |

## Test your own computer

Press **About** at the bottom left, and then **Speed test**. A second window opens. It makes a ring with 2 million triangles, opens it, checks it and turns it for five seconds. Then it shows the results, with a button to copy them. The ring is a temporary file, and is removed again.

To test with a model of your own, start the app with `stowbench.exe --speed-test "my model.3mf"`.

In a normal window, the number of frames can't go above what your screen shows, often 60 a second. The speed test doesn't wait for the screen, so its number can be much higher.

## Results for each release

There is no release yet. For each one, the results of the speed test on a real laptop are added here.

| Version | Computer | Opening | Mesh check | Turning | Slowest moments |
|---|---|---|---|---|---|

## Results for each change

Every change to the code is measured on Windows. The results are in the summary of its checks on GitHub. The change is refused if opening, checking, repairing, rebuilding, painting, cutting or saving the 2 million triangles takes more than 5 seconds each, or needs more than 2 GB of memory. Simplifying them to half may take 30 seconds. The computers that do this have no graphics card, so turning is measured there but not judged.

To run the same test yourself:

```
cargo bench --bench speed
```

These were the results on 2026-12-25 (painting and cutting on 2026-12-26), on a Linux computer with 4 processor cores. "Memory set aside" is the most that StowBench asked for during the job, on top of the open model. It asks for a little more than it needs, to find out early if there is enough.

| Job | Time | Memory set aside |
|---|---|---|
| Open an OBJ | 0.64 s | 225 MB |
| Open an STL | 0.21 s | 300 MB |
| Open a 3MF | 1.27 s | 144 MB |
| Open a painted 3MF | 1.36 s | 154 MB |
| Mesh check | 0.56 s | 160 MB |
| Save as STL | 0.47 s | 300 MB |
| Save as OBJ | 1.12 s | 223 MB |
| Save as 3MF | 2.33 s | 144 MB |
| Save as a painted 3MF | 2.71 s | 153 MB |
| Repair | 2.00 s | 500 MB |
| Rebuild, to about as many triangles | 3.28 s | 760 MB |
| Simplify to half | 10.28 s | 1200 MB |
| Fill everything with a click | 0.56 s | 59 MB |
| Get the brush ready | 1.48 s | 500 MB |
| 100 steps of a brush stroke, 3 mm wide | 0.03 s | 1 MB |
| 100 steps of a brush stroke, 30 mm wide | 1.84 s | 2 MB |
| Fill up to sharp edges, all of it, shown before a click | 0.43 s | 52 MB |
| Paint a band | 0.06 s | 4 MB |
| Cut a painted model in two | 0.67 s | 172 MB |
| Split a painted band by color | 3.61 s | 529 MB |
| Arrange 500 parts on plates (2 million triangles, Bambu Lab A1, 11 plates) | 1.90 s | 8 MB |
| Resize | less than 0.01 s | none |

A fast brush stroke needs a few steps for each picture on the screen. A fill up to sharp edges is worked out again only when the mouse leaves the area that is shown.

Saving takes longer than opening, because StowBench reads every copy again to make sure it is right.
