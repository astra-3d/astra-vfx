# Astra VFX

An open-source tool for visual effects, for games and film: liquids, smoke, fire, lightning, particles and spells, in one graph.

**It is at its beginning.** The architecture and the document stand; nothing is simulated yet. [docs/status.md](docs/status.md) says exactly what works.

## The idea

A spell is rarely one thing. A fireball is fire, smoke, sparks, a light and a shock of dust, and today each comes from another program. Here they are nodes of one graph that feed each other: lightning lights the smoke, sparks leave trails of fire, water puts it out.

- **Four solvers, four kinds of results.** Liquid, gas, particles and lightning all give points, lines, volumes or surfaces. Whatever draws or exports those works for every effect, also for solvers that come later.
- **Live.** Change a number and the effect changes while it plays, on the graphics card.
- **For games and film.** The same effect as a picture sheet for a phone game, or as volumes and meshes for a film.
- **Windows, Linux and macOS**, on graphics cards of every brand, with a window and without.

It is built with [Astra](https://github.com/astra-3d/astra-gui), a GUI framework in pure Rust, and is the sister of [Astra Tree](https://github.com/astra-3d/astra-tree) and [Astra Terrain](https://github.com/astra-3d/astra-terrain).

## Read on

| | |
|---|---|
| [PROJECT.md](PROJECT.md) | goals, the road, risks |
| [docs/architecture.md](docs/architecture.md) | how it is built, and why it will be fast |
| [docs/decisions.md](docs/decisions.md) | what was decided, and why |
| [docs/papers.md](docs/papers.md) | the research we learn from |
| [docs/status.md](docs/status.md) | what works today |

## Licence

MIT or Apache-2.0, at your choice.

Astra VFX is not affiliated with JangaFX, SideFX or any other maker of effects software. Names of their products are trademarks of their owners.
