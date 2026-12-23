# Status

As of 23 December 2026. Step 1 of the road in [PROJECT.md](../PROJECT.md) is done. Step 2 is there but for memory shared between solvers, and steps 3 and 4 have begun.

## Works

- Each batch slot can use its own seed for particles, trails and lightning. Omit it to keep the file seed.

- **The document** (`vfx-model`). Nineteen kinds of nodes with their pins and settings, listed in [nodes.md](nodes.md); links that are checked, without circles; gradients and curves; waves, envelopes and curves that drive any number; files that are checked when they are read; three examples.
- **The window** (`astra-vfx`): the 3D view above the timeline, the graph above the settings. Panels can be resized, hidden, or fill the window.
  - *Files*: new, open, recent files, save, save as, examples, a picture of the 3D view. It asks before something unsaved is lost, and keeps a copy of it, so that a closed window or a crash loses about a second of work.
  - *Graph*: add, connect, move, rename, turn off, delete, cut, copy, paste, duplicate, tidy up, undo; notes that take the nodes in them along.
  - *Settings*: of one node, of several of one kind at once, or name and seed of the effect. Curves are drawn on a graph with ten shapes to begin with. The ring beside a number lets a new curve, envelope or wave drive it. Those with a star are also under *Favorites*.
  - *Library*: every kind of node with what it does, to search, click or drag.
  - *Timeline*: jump to any moment (at once where it has played since the last edit, else step by step from the beginning), single steps, speed, looping, and the numbers that change over time, whose start and length can be dragged.
- **Particles** (`vfx-plan`, `vfx-spark`): start in or on shapes, fly, are moved by all five forces, hit colliders, have trails and colours, glow and flicker. *Variety* makes most of them small and short-lived and few large and fast, and lets bursts fly in uneven jets. Trails longer than a tenth of a second bend along the way that was flown. With *Splits*, some burst into up to eight smaller ones on their way. Smoke or fire linked to *Wind* takes them along. An effect with an *Envelope* starts over when it ends; others go on. An edit shows while it plays.
- **Lightning** (`vfx-plan`, `vfx-spark`): strikes from one shape to another, feels its way, flashes and goes out flickering, with forks and twigs; the end shape and colliders stop it. It needs both a *Start* and an *End*.
- **Smoke and fire** (`vfx-plan`, `vfx-flow`): come from shapes, particles and lightning, rise when hot, burn and expand, fade and cool. Fuel burns where it meets air, so flames have a skin, tongues and an end; *Air* goes from there to an explosion, *Flicker* tears flames apart, and *Soot* and *Brightness* say what is left and how it shines. It is pushed by all forces and flow around colliders. Blocks are there only where matter is. *Smoke color* and *Fire color* take gradients. An edit shows while it plays; standing still, the effect is played again up to that moment.
- **Liquid** (`vfx-plan`, `vfx-flow`, `vfx-draw`): comes from shapes, falls, splashes, flows around colliders, comes to rest without losing volume, and vanishes in drains. From water to slime with *Thickness*, from calm to lively with *Splash*. Clear, or painted by a gradient across its source, and paints mix. Single drops fly as spray, without cells. With *Glow* it is lava: every drop has a heat of its own that goes over to those beside it, the skin cools by *Cool*, gets dark and at last solid, and lies in folds across the flow, between which what is hot shows.
- **Light on smoke** (`vfx-plan`, `vfx-draw`): from fire, from *Light* nodes that are a sun or a lamp, and from particles and lightning linked to one. Without a sun in the effect there is a white one, with a blue sky. Smoke hides sparks and lightning behind it.
- **The 3D view**, left of the graph: particles, lightning, smoke with its own shadows, fire, a floor and the outlines of all *Shape* nodes that are on, the selected ones in another colour. Click a shape to select it, and move, turn or size it with handles. Drag to turn, with Shift or another button to move, scroll to zoom, F or a double-click to see everything; edits leave the camera where it is. Space plays and pauses.
- **The profiler**, below the 3D view and as `astra-vfx --example Fireball --profile`: what every part of every node and of the drawing costs on the graphics card and on the processor, on average and at worst and when, how much there is of everything, the memory, and buffers that are made while it plays.
- **Counting, sorting and timing on the graphics card** (`vfx-gpu`), for up to 33 million elements, with the number of elements read on the card itself. Gas gives out its blocks with it.
- **Picture sheets** (`vfx-export`): all frames of an effect next to each other in one PNG with an open background, from *File*, from the settings of a *Picture Sheet*, or as `astra-vfx --example Fireball --sheet OUT.png`. The eye looks from the side of the 3D view and goes as near as nearly everything fits. An effect without an end is written as a loop of the length that the node says, without a jump, and the program says how many frames a second it is meant for. The window stays usable meanwhile. 64 frames of 256 pixels took 2 to 4 s for the examples (M4).
- **Volumes** (`vfx-export`): smoke and fire as OpenVDB, one file for each frame, with `density`, `temperature`, `flame` and `velocity`, from *File*, from the settings of *Volume Files*, or as `astra-vfx --example Fireball --volumes OUT.vdb`. Checked by hand with the OpenVDB 13 in Blender 5.2: it reads all grids, places are right, and Y up and Z up agree in every cell that was compared. No other program was tried. 98 frames of *Fireball* took 3.5 s (M4).
- **Rock** (`vfx-draw`): a *Shape* with the look *Rock* is part of the scene, with bulges, folds, shadows and the light of lava and fire on it. It hides smoke, sparks and liquid behind it.
- **Without a window**: writing examples to files, and pictures of the window.

## Not there yet

- The window itself cannot tell what each pass costs, as Astra does not ask the graphics card for that. The profiler measures on a device of its own; of the window it shows the length of frames and the work of the processor.
- Liquid: *Foam* comes up while something is linked to its output, and is always drawn with its liquid, whatever that is. Sources and lights take nothing from it yet. Smoke hides it only together with its liquid, bubbles below the surface are not drawn, and clear water does not bend it. There are at most 65,536 flecks for each liquid; after that the oldest go first. *Tension* is held back where cells are so small that it would tremble: with 3 cm all of it works, with 2 cm no more than about 0.3. Strong tension lets a ball that floats without gravity wander by some centimetres in a second. Sources give liquid only from shapes, not from particles or lines. Clear water bends the floor, paint, sparks and smoke behind it, but not other clear water, and only its nearest surface is drawn. Lamps and fire do not light it, only a sun and the sky. Its shadow falls on the floor and on the shapes of its *Colliders* (with several liquids, on those of one), and spray throws none. Smoke is either before it or behind it, by where the smoke begins to be dense. Where a sheet gets thinner than the drops can fill, it tears into holes. Neither pushes the other. A liquid can have a million drops and touch 2 million cells; what is beyond that is cut off, and the status line says so. The thickest one still flows, slower the larger the cells are.
- *Scene* does nothing: everything that is on is drawn, linked to a scene or not, and so it is in a picture sheet. A sheet holds at most 600 steps (10 s) of an effect that has an end. In one without, the last third of the frames turns into those before the first, so for a moment two states can be seen through each other, such as two bolts of lightning. It has 8192 pixels along a side at most. Clear water bends nothing in it, as there is nothing behind it. The few sparks that fly farthest leave the frame. The settings of all these nodes are a first draft, and until the first release files may break.
- Lava: its folds lie where drops of the same age are, not where the crust is really pushed together, so they are very even. Where it is quite cold it looks smoother and browner than the rock beside it. Foam on it takes a wrong colour.
- Rock: *Shape* nodes with the look *Rock* are all of the same dark stone, up to 64 of them; there is no colour, wood or picture for them yet. What is seen has bulges that the solvers do not know. Only the first lava and the first gas light it, through whatever is between, and it lights nothing back. It throws no shadow on the floor. Other shapes are only seen as outlines.
- One liquid has at most a million drops. After that nothing more comes out, so a source that never ends needs a drain.
- Smoke can seep through a wall that lies exactly between two cells, as such faces count as half open. Liquid does not.
- Gas: one *Gas* node can fill 4.2 million cells in a space of 512 cells along each side, and takes about 245 MB for that, whether it is filled or not. What does not fit is cut off, and the line at the bottom of the window says so; it does not for what leaves the space. Sources too large for the space get larger cells than the setting says. Matter from points and lines has no speed of its own, and is at most 4 cells thick. Colliders stand still for the flow, even when they move.
- Light: it falls only on smoke. Lamps and fire are counted once for each block of 8 cells, so in very thick smoke their light is coarse. At most 128 lamps, and 24 of all particles or pieces of a *Light* stand for the rest. Smoke between a block and the fire beside it does not weaken that light.
- Smoke hides sparks and lightning by three distances for each pixel, so in thin smoke with gaps they can be a little too bright or too dark. They hide nothing themselves.
- Particles: they start only from shapes, not from other particles or lines. A trail remembers at most 24 places, fewer with very many particles, and from about 1.7 million on it is a straight streak. Those that burst do so once, and are part of the number that the source gives, so with *Splits* fewer are seen at first. The wind is that of the step before. Very fast ones can pass through thin colliders. After an edit everything alive is computed again as if it had always been so; where that is too much for one frame (about 16 million moves of a particle), those that fly play on and only new ones follow the edit.
- Lightning: a bolt keeps its shape while it glows, so long arcs do not crawl yet.
- The window: panels cannot be moved to another place, and their arrangement is not kept. The timeline has no keyframes of its own; numbers change by nodes. There is no list of random variants. Meshes and particles cannot be exported yet, only pictures, picture sheets and volumes. Volume files do not hold the colours of smoke and fire; they are not packed, so *Fireball* takes 260 MB for 98 frames. Rates that do not divide 60, such as 24, take the nearest step, so a frame can be up to a 120th of a second off.
- Handles work along one axis at a time, and only for one node. Numbers that a link drives have none.
- To go back at once, smoke and liquids take up to 384 MB of memory on the card, on small cards too. After an edit while it plays, nothing is kept until it starts over.
- After a jump in time with very many particles (more than about 270 million moves), the oldest ones are missing at first.

## Measured

Apple M4, Metal, middle of 30 rounds: `cargo run --release -p vfx-gpu --example measure_gpu`.

| | 1,048,576 | 4,194,304 |
|---|---|---|
| Running sums | 0.30 ms | 1.21 ms |
| Sorting by 16 bits, with a value each | 2.15 ms | 7.95 ms |
| Sorting by 32 bits, with a value each | 4.26 ms | 15.81 ms |

About 1,066,000 living particles, one step: `cargo run --release -p vfx-spark --example measure_sparks`.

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

Fire in cells of 5, 3 and 2 cm, one step: `cargo run --release -p vfx-flow --example measure_gas`. **The target of 10 ms for 2 million cells is not reached**; it takes 15 to 18.

| | Graphics card | Of that, pressure |
|---|---|---|
| 0.38 million cells | 3.0 ms | 1.2 ms |
| 1.13 million cells | 8.3 ms | 3.2 ms |
| 2.78 million cells | 20.9 ms | 7.7 ms |

After its one round of pressure, the usual difference between what flows into a cell and out of it was 0.1 % of the highest speed.

Whole frames of the examples with everything in them, 1600 × 1300 pixels, a step and its picture on the graphics card: `astra-vfx --example NAME --profile`. Runs differ by up to a fifth, as another program uses the card now and then.

| | Cells | Graphics card |
|---|---|---|
| *Fireball*, 0.77 s | 73,000 | 3.5 ms |
| *Fireball*, 1.53 s | 270,000 | 5.4 ms |
| *Fireball*, 2.3 s | 449,000 | 7.4 ms |
| *Fireball*, 2.95 s | 581,000 | 8.8 ms |
| *Campfire*, 1.0 s | 163,000 | 8.1 ms |
| *Campfire*, 3.0 s | 827,000 | 14.4 ms |
| *Lava*, 4.0 s, half of it for drawing rock | 227,000 and 362,000 drops | 13.9 ms |
| *Thunderstorm*, 2.0 s | 615,000 | 7.5 ms |
| *Thunderstorm*, 4.0 s, its largest | 921,000 | 10.4 ms |
| *Splash*, 0.8 s | 212,000 and 193,000 drops | 5.5 ms |
| *Splash*, 1.5 s | 960,000 and 193,000 drops | 10.9 ms |
| *Splash*, 2.0 s, its largest | about 1,150,000 and 193,000 drops | 13.4 ms |
| *Splash*, 4.6 s | 298,000 and 120,000 drops | 5.0 ms |

With smooth edges, *Tension* and *Foam*, which came after this table, and with lists of the cells that have work, clear water takes 7.2 ms on average and 12.9 ms at its largest, measured while a browser was open. None of the steps takes more than 16.7 ms. The target of a million drops in 14 ms has not been measured.

None of the steps of *Fireball* and *Campfire* takes more than the 16.7 ms that 60 frames a second allow; the slowest took 9.3 and 11.5 ms. Most goes into drawing smoke (a third), the pressure (a fifth) and moving (a sixth). Sparks with bent trails take less than 0.3 ms. The processor needs about 0.4 ms.

## Checked

- The document gives the same bits on Linux, macOS and Windows, in CI.
- The window on macOS (Apple M4). **Nobody has seen it on Windows or Linux**, where only the tests run.

## Many effects

A host with its own frame encoder can use Batch::stage_with, publish the
draw ranges and call Batch::record_pending before drawing. Submit that
encoder before the next step. A later step submits any skipped step first.
For a simulation without drawing, use advance_with or submit_pending.
In a 2560 × 1440 release run on Apple M4 with 1,000 emitters, the engine
frame went from 248 / 251 / 251 to 212 / 212 / 213 Rust heap calls with
a shared submission and to 206 / 206 / 207 with input reuse. These are
median / p99 / maximum for the first 500 frames after 1,000 warm-ups.
The engine without effects still used 128 / 128 / 129 calls.

The opt-in Batch in vfx-spark accepts one particle or lightning emitter per plan.
A caller submits stable slots in priority order. An update advances one live particle
step. Fixed inputs can skip earlier steps once all their particles have died.
Missing slots release their pages. Extent::of gives conservative bounds where
available. To filter draws or replay several steps, call Batch::advance for each
step and Batch::publish once for the final ranges. On Apple M4 the GPU comparison with
uninterrupted motion matched birth numbers, point records and trail histories. Read Groups from
vfx-gpu for the combined draw. The standalone editor still uses Sparks and Bolts.
Animated plan evaluation can still allocate. Allocation counts remain open.

Run `cargo run --release -p vfx-spark --example measure_batch` for repeated
assets and add `-- --distinct` for separate plans. These cases measure simulation
only. The count is a candidate interval, including particles whose individual life
ended early. No 200,000-living-particle acceptance result follows from this count.

Use `-- --live` to time step ten of 300 emitters. Two rates give exactly
200,000 births in ten steps. The shortest life exceeds ten steps. The example
checks the GPU records after warm-up and samples only the tenth step. All
readback is outside the timed interval.

On Apple M4 with Metal in release mode, three rounds of 100 samples of the
tenth step for 300 instances with 200,000 living points and one force took
0.0602 / 0.0715 / 0.0732 ms on the GPU and 0.0852 / 0.1670 / 0.1913 ms on
the CPU (median / p99 / worst). This is simulation only with two fixed plans,
no drawing or window. The machine was 93.8% CPU idle and reported 0% GPU
use just before the run. These times do not include game scheduling.

## Optional scene inputs

Batch::with_ground accepts one fixed grid with 2 to 513 vertices per side.
Inputs::ground maps the local simulation to that grid. The first contact
reflects the point by its bounce setting and ends the step at the surface.
Points outside the grid or travelling more than seven grid intervals in
combined horizontal distance per step retire. There is no second bounce
in that step. Inputs::source affects births only. Inputs::aim replaces the
lightning end shape, preserving the authored colliders. The host must
supply the original inputs for each replayed step. The editor needs no
engine dependency and its default paths use no external surface.
