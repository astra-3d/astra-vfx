# Status

As of 23 December 2026. Step 1 of the road in [PROJECT.md](../PROJECT.md) is done. Of step 2 the part that particles need is there, and step 3 has begun.

## Works

- **The document** (`vfx-model`). Nineteen kinds of nodes with their pins and settings, listed in [nodes.md](nodes.md); links that are checked, without circles; gradients and curves; waves, envelopes and curves that drive any number; files that are checked when they are read; three examples.
- **The window** (`astra-vfx`): the 3D view above the timeline, the graph above the settings. Panels can be resized, hidden, or fill the window.
  - *Files*: new, open, recent files, save, save as, examples, a picture of the 3D view. It asks before something unsaved is lost, and keeps a copy of it, so that a closed window or a crash loses about a second of work.
  - *Graph*: add, connect, move, rename, turn off, delete, cut, copy, paste, duplicate, tidy up, undo; notes that take the nodes in them along.
  - *Settings*: of one node, of several of one kind at once, or name and seed of the effect. Curves are drawn on a graph with ten shapes to begin with. The ring beside a number lets a new curve, envelope or wave drive it. Those with a star are also under *Favorites*.
  - *Library*: every kind of node with what it does, to search, click or drag.
  - *Timeline*: jump to any moment, single steps, speed, looping, and the numbers that change over time, whose start and length can be dragged.
- **Particles** (`vfx-plan`, `vfx-spark`): start in or on shapes, fly, are moved by all five forces, hit colliders, have trails and colours, and glow. An effect with an *Envelope* starts over when it ends; others go on. An edit shows while it plays.
- **Lightning** (`vfx-plan`, `vfx-spark`): strikes from one shape to another, feels its way, flashes and goes out flickering, with forks and twigs; the end shape and colliders stop it. It needs both a *Start* and an *End*.
- **The 3D view**, left of the graph: particles, lightning, a floor and the outlines of all *Shape* nodes that are on, the selected ones in another colour. Click a shape to select it, and move, turn or size it with handles. Drag to turn, with Shift or another button to move, scroll to zoom, F or a double-click to see everything; edits leave the camera where it is. Space plays and pauses.
- **Counting, sorting and timing on the graphics card** (`vfx-gpu`), for up to 33 million elements, with the number of elements read on the card itself. No solver uses it yet.
- **Without a window**: writing examples to files, and pictures of the window.

## Not there yet

- Of step 2: the block map and memory pools. Times cannot be measured inside the window, as Astra does not ask for that feature.
- **Liquid and Gas are not simulated.** *Light*, *Scene* and *Picture Sheet* do nothing either: all particles and bolts that are on are drawn, linked to a scene or not. The settings of these nodes are a first draft: what a solver really needs shows when it is built, and until the first release files may break.
- Particles: they start only from shapes, not from points or lines of others. A trail is a straight streak along the speed, not the way that was flown. Very fast ones can pass through thin colliders. After an edit everything alive is computed again as if it had always been so; where that is too much for one frame (about 16 million moves of a particle), those that fly play on and only new ones follow the edit.
- Lightning: a bolt keeps its shape while it glows, so long arcs do not crawl yet. Sources and lights do not take its lines yet.
- The window: panels cannot be moved to another place, and their arrangement is not kept. The timeline has no keyframes of its own; numbers change by nodes. There is no list of random variants. Nothing can be exported but pictures.
- Handles work along one axis at a time, and only for one node. Numbers that a link drives have none.
- After a jump in time with very many particles (more than about 270 million moves), the oldest ones are missing at first.

## Measured

Apple M4, Metal, middle of 30 rounds: `cargo run --release -p vfx-gpu --example measure`.

| | 1,048,576 | 4,194,304 |
|---|---|---|
| Running sums | 0.30 ms | 1.21 ms |
| Sorting by 16 bits, with a value each | 2.15 ms | 7.95 ms |
| Sorting by 32 bits, with a value each | 4.26 ms | 15.81 ms |

About 1,066,000 living particles, one step: `cargo run --release -p vfx-spark --example measure`.

| | Graphics card | Processor |
|---|---|---|
| One force | 0.71 ms | 0.05 ms |
| Three forces | 0.74 ms | 0.05 ms |
| Three forces and turbulence | 0.79 ms | 0.05 ms |

Lightning, one step, by the same program:

| | Graphics card | Processor |
|---|---|---|
| 9 bolts with 1,080 branches | 0.10 ms | 0.07 ms |
| 315 bolts with 37,800 branches | 2.1 ms | 0.06 ms |

Drawing all these was not measured.

## Checked

- The document gives the same bits on Linux, macOS and Windows, in CI.
- The window on macOS (Apple M4). **Nobody has seen it on Windows or Linux**, where only the tests run.
