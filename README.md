# Astra VFX

An open-source tool for visual effects, for games and film: liquids, smoke, fire, lightning, particles and spells, in one graph.

**It is at its beginning.** The window, the document, particles, lightning, smoke, fire and liquids work, and picture sheets for games and OpenVDB volumes for film can be exported. [docs/status.md](docs/status.md) says exactly what works.

![The window with a fireball: the 3D view above the timeline, the node graph above the settings of the fire](docs/images/node-graph.png)

## The idea

A spell is rarely one thing. A fireball is fire, smoke, sparks, a light and a shock of dust, and today each comes from another program. Here they are nodes of one graph that feed each other: lightning lights the smoke, sparks leave trails of fire, water puts it out.

- **Four solvers, four kinds of results.** Liquid, gas, particles and lightning all give points, lines, volumes or surfaces. Whatever draws or exports those works for every effect, also for solvers that come later.
- **Live.** Change a number and the effect changes while it plays, on the graphics card.
- **For games and film.** The same effect as a picture sheet for a phone game, or as volumes and meshes for a film.
- **Windows, Linux and macOS**, on graphics cards of every brand, with a window and without.

It is built with [Astra](https://github.com/astra-3d/astra-gui), a GUI framework in pure Rust, and is the sister of [Astra Tree](https://github.com/astra-3d/astra-tree) and [Astra Terrain](https://github.com/astra-3d/astra-terrain).

## Run

Needs a stable Rust toolchain, and on Linux `pkg-config` and the development files of fontconfig (`libfontconfig1-dev` on Debian and Ubuntu).

```sh
cargo run --release -- --example Fireball       # or Splash, Thunderstorm
cargo run --release -- --example Fireball --write my.avfx
cargo run --release -- my.avfx
```

| In the window | Input |
|---|---|
| Add a node | Right-click free space, Tab, or drag one from the library |
| Connect | Drag from a dot to another, or into free space for a new node |
| Drive a number | Drag a *Number* onto a card |
| Remove a wire | Right-click it |
| Move around in the graph, zoom | Middle button or Space and drag, scroll |
| Turn, move, zoom the 3D view | Drag, Shift and drag, scroll |
| Play, pause | Space |
| Change a number | Drag its name (Shift: faster, Alt: finer), or click it and type |
| Change a gradient | Click to add a colour, drag to move it, double-click to change it, right-click to remove it |
| Draw a curve | Click to add a point, drag it or its handles, double-click to remove it |
| Let a number change over time | Click the ring in front of it |
| Move, turn, size a shape | Click it in the 3D view, then W, E or R and drag a handle |
| Jump in time | Drag on the ruler of the timeline; comma and full stop go by single steps |
| Note around nodes, tidy up | C in the graph, Ctrl or Cmd with L |
| Cut, copy, paste, duplicate | Ctrl or Cmd with X, C, V, D |
| Undo, redo, save | Ctrl or Cmd with Z, Shift+Z, S |

## Read on

| | |
|---|---|
| [PROJECT.md](PROJECT.md) | goals, the road, risks |
| [docs/architecture.md](docs/architecture.md) | how it is built, and why it will be fast |
| [docs/decisions.md](docs/decisions.md) | what was decided, and why |
| [docs/papers.md](docs/papers.md) | the research we learn from |
| [docs/status.md](docs/status.md) | what works today |

## Licence

MIT or Apache-2.0, at your choice. The icons are from [Phosphor](https://phosphoricons.com) (MIT), the Inter font is under the SIL Open Font License; see [assets](assets/README.md).

Astra VFX is not affiliated with JangaFX, SideFX or any other maker of effects software. Names of their products are trademarks of their owners.
