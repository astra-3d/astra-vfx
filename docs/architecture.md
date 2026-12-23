# Architecture

What exists today is in [status.md](status.md). This is the plan that the rest is built to; numbers marked *target* were not measured.

## The picture

```
 my-spell.avfx (JSON)
        │ read and checked
        ▼
 ┌────────────┐  Effect: nodes, links, settings, gradients, seed;
 │ vfx-model  │  the table of all nodes; values over time
 └─────┬──────┘
       ▼
 ┌────────────┐  Plan: which solver runs when, with which shapes,
 │ vfx-plan   │  forces and sources, and how much memory it needs
 └─────┬──────┘
       │            ┌────────────┐  pools, sparse blocks, counting,
       │            │  vfx-gpu   │  sorting, timing. Knows no effect
       │            └─────┬──────┘
       ├──────────────────┤
       ▼                  ▼
 ┌────────────┐    ┌────────────┐
 │ vfx-spark  │    │ vfx-flow   │   the solvers
 │ particles  │    │ gas        │
 │ trails     │    │ liquid     │
 │ lightning  │    │            │
 └─────┬──────┘    └─────┬──────┘
       └────────┬────────┘
                ▼
     points · lines · volumes · surfaces     ◄── the waist
                │
       ┌────────┴────────┐
       ▼                 ▼
 ┌────────────┐    ┌────────────┐
 │ vfx-draw   │───►│ vfx-export │   picture sheets, meshes, volumes
 └─────┬──────┘    └─────┬──────┘
       └────────┬────────┘
                ▼
         ┌────────────┐
         │ astra-vfx  │   window and command line (Astra GUI)
         └────────────┘
```

| Crate | Owns | Needs a graphics card |
|---|---|---|
| `vfx-model` | the document, its file format, the table of nodes and settings, numbers over time | no |
| `vfx-plan` | turning a graph into a flat list of work for a frame, and its cost in memory | no |
| `vfx-gpu` | everything on the graphics card that is not about effects; the four kinds of results | yes |
| `vfx-spark` | particles, trails, lightning: cheap enough to run live in a game | yes |
| `vfx-flow` | gas and liquid, on one grid with one pressure solver | yes |
| `vfx-draw` | light, volumes, surfaces, sprites. For the viewport and for exported pictures | yes |
| `vfx-export` | files | only to read results back |
| `astra-vfx` | the editor and the command line. The only one that knows Astra GUI | yes |

A crate knows only those above it in this table, never the other solver, and a test checks it. **A crate is made in the step that fills it**, not before; the test already has the whole table.

## The waist

This is what makes one program for all effects possible. Solvers do not know each other, and drawing and exports do not know solvers. They meet in four kinds of results:

| | Points | Lines | Volume | Surface |
|---|---|---|---|---|
| Particles | ● | trails | | |
| Lightning | | ● | | |
| Gas | | | ● smoke, heat, fire | |
| Liquid | ● foam and spray | | | ● |
| **Drawn as** | sprites, meshes | ribbons, glow | light through smoke | water, lava |
| **Exported as** | particle caches | meshes | OpenVDB | meshes, animation in textures |
| **All together** | picture sheets and sequences | | | |

Four solvers times six exports would be 24 pieces of work that grow with every solver. With a waist it is four plus six.

**Solvers feed each other through the same waist.** A *Source* takes shapes, but also points and lines. So lightning can set smoke free along its path, and sparks can leave fire behind, without either solver having code for it.

## The document

An effect is a graph without circles. A node has a kind, settings and named pins; a link goes from an output to an input that carries the same thing. Inputs such as *Forces* take many links, others take one.

- **One table** (`kind.rs`) lists every kind with its pins and settings: name, range, unit, default, what it does. The editor, the file format, the checks and [nodes.md](nodes.md) all come from it.
- **Any number can be driven** by a link instead of being typed, so a wave or an envelope can move everything.
- **Numbers over time are pure functions of time.** They can be asked for at any frame in any order, so scrubbing works, and they are equal to the last bit on every system.
- **Files hold only what differs** from the defaults, and links by the names of pins, so new pins and settings do not break old files.

## Time

An effect has a fixed step, not the time that a frame happened to take, so it looks the same on slow and on fast machines and in exports. A simulation can only be reached through the frames before it. So while it plays, every eighth step or so is kept whole on the graphics card (`Keep` in `vfx-gpu`), and going back takes only the steps after one of them. The result is the same to the last bit. Where memory ends, every other step goes. The processor does not wait to learn how much there is to copy: it takes a little more than there was a few steps ago, and drops the step if that was too little. An edit forgets them all.

## Speed

**Rules.** They hold for every solver from its first version.

1. **Nothing waits for the processor.** While an effect plays, counts and sizes stay on the graphics card, which decides itself how much work comes next. Numbers for the window arrive a few frames late.
2. **Only where something is.** Empty space costs neither time nor memory.
3. **Nothing is allocated while playing.** All memory is taken before, from an estimate that people see. A full pool stops growing and says so; it never crashes.
4. **Small data.** Positions are kept relative to their block, in 16 bits where measurements show that this is enough. On graphics cards memory traffic is usually the limit.
5. **The window stays smooth.** Interface and simulation share one queue, so a solver hands in its work in slices of a few milliseconds. If it cannot keep up, the effect plays slower and the window does not.
6. **Measured, not believed.** Every pass has a name and a time, in the program and in a timing example. A change that claims to be faster shows both numbers. Two ideas for the same thing are both built small and compared.
7. **Idle means idle.** When nothing plays and nothing changes, nothing is computed.

**Blocks.** Space is divided into blocks of 8 × 8 × 8 cells. A flat map has one number for every possible block: its place in the pool, or none. For 1024³ cells that is 128³ entries, 8 MiB, and finding a cell takes one read. There is no tree.

The map is **made anew at every step** from what is there now: mark blocks, count them, give out places. Nothing is patched, so nothing can go stale. Old and new map live side by side, and as moving a quantity along the flow reads old places and writes new ones anyway, the move to the new layout comes free.

**One pressure solver** for gas and liquid. It takes most of the time in both, so work on it pays twice. It is multigrid over the one flat map: a block has 8, 4, 2 and then 1 cell along each side, and after that few enough are left to store the whole space. It starts from the pressure of the step before. Gas and liquid use it.

**Particles to grid.** The usual ways are sorting particles first, or adding with atomics. Adding numbers with a decimal point atomically is missing in DirectX 12 through wgpu, and gives other results with every run, as the order of adding changes them. Whole numbers do not have either problem. So the liquid adds whole numbers, and only to the cell that a drop is in.

**Budgets** for an Apple M4 with 16 GB, a small machine for this work. All are *targets*:

| | Target for one step |
|---|---|
| 1 million particles with three forces | 3 ms |
| Lightning with 1,000 branches | 1 ms |
| Smoke in 2 million active cells | 10 ms |
| Liquid with 1 million particles, without its surface | 14 ms |
| Its surface | 8 ms |
| From an edit to the changed picture | the next frame |

## Every system, every graphics card

Everything runs through wgpu: Metal on macOS, Vulkan on Linux, DirectX 12 or Vulkan on Windows. Shaders are written once, in WGSL. What wgpu 31 offers sets the base:

| | Metal | Vulkan | DirectX 12 | So |
|---|---|---|---|---|
| Atomic adding of 32-bit floats | newer chips | with an extension | no | the base never needs it |
| Subgroups | yes | yes | yes | an extra, as not every card has them |
| Times inside a pass | not on Apple chips | yes | yes | every timed step is a pass of its own |
| Size of one buffer | differs | differs | differs | pools can be split; 128 MiB is all that is certain |

An extra path must give the same result as the base, and a test runs both.

Without a graphics card it still works, slowly, through the software drivers that CI uses. There is no second implementation for the processor: two would drift apart.

**How equal are results?** Document, plan and numbers over time are equal to the last bit everywhere. Simulations repeat exactly on one machine; between graphics cards they may differ a little, as makers round differently, and small differences grow in a flow. Who needs one result for a team exports it. Tests check what must hold everywhere, such as volume and momentum, not exact pictures.

## Safety

- No `unsafe` code in the workspace.
- Effects hold data only: no scripts, no expressions, no shaders.
- Reading checks everything, with limits on nodes, links and size. Errors are sentences for people.
- The plan estimates memory before anything is allocated. An effect that asks for too much is refused, not tried.
- Loops in shaders have fixed upper ends, so no effect can hang a graphics card.
- Files are written next to the old one and then moved over it.

## The window

Built with Astra GUI, whose device is also the one that computes, so results are drawn without a copy.

```
 main.rs       command line, starting the window, pictures of it
 window.rs     the four panels, how they share the window, shortcuts
 bars.rs       the menus, and the line at the bottom
 files.rs      opening, saving, the question before, the copy of what is not saved
 view.rs       the 3D view; vfx-draw draws it
 hands.rs      what lies over it: turning the eye, selecting, handles, axes
 timeline.rs   the ruler, the buttons to play, numbers over time
 player.rs     which moment is shown, and the solvers that bring it there
 graph.rs      cards, pins, wires and notes on the canvas of Astra, and the mouse
 board.rs      where cards and wires are, made anew from the effect after an edit
 library.rs    all kinds of nodes, to add them
 document.rs   the open effect with undo; every edit goes through it
 settings.rs   settings and favorites, made from the table of kinds
 curves.rs     the graph on which curves are drawn
 parts.rs      buttons and lines that several of them use
 look.rs       colours, sizes, texts and icons
```

**The graph is our own**, on the canvas of Astra, which brings moving around, zoom, selecting and dragging. The node editor of Astra has a fixed look and allows one link at an input. Ours has dark cards with rows of named pins, coloured by what they carry, and inputs that take many wires.

**Icons** are those of [Phosphor](https://phosphoricons.com) in two tones. The library comes as a font made from its SVG files, so icons are drawn as text is: sharp at every zoom, in any colour, in the same draw call.

**Still missing in Astra:** optional features when the device is made, for timing and subgroups. Today it asks for none.
