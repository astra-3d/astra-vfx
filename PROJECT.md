# Project

## Goal

One free program for every visual effect of a game or a film, that one person can learn and a studio can put into its build.

1. **All in one graph.** Liquids, smoke, fire, lightning, particles and what they do to each other.
2. **Extremely fast.** Changing a setting shows at once, while the effect plays. Speed is a rule of the design, not a later step: see [docs/architecture.md](docs/architecture.md#speed).
3. **The whole range.** A picture sheet for a small game, an effect that runs live in an engine, volumes and meshes for a film: settings and exports of the same graph.
4. **The same tool on Windows, Linux and macOS**, on graphics cards of every brand. No CUDA, and nothing that only one maker has.
5. **Our own algorithms.** We learn from published research and design our own.
6. **Open and safe.** MIT or Apache-2.0, files that people can read, and no code that runs from an effect someone sent you.

## Not goals

- Reading or writing the project files of other effects programs, or copying their icons, names or presets.
- Exact physics. A setting is there because it changes how an effect looks.
- Being a general modelling program, a compositor or a game engine.

## The road

Each step ends with something that can be used and measured. Those that need less come first, and each later one stands on what the earlier ones built.

| Step | What | Why here | State |
|---|---|---|---|
| 1 | **Document**: nodes, links, settings, values over time, files; a window that shows and edits the graph | Everything reads it | done |
| 2 | **Ground**: memory pools, counting, sorting and timing on the graphics card, tested on three systems; the viewport | Every solver stands on it, and it decides how fast all of them can be | begun |
| 3 | **Sparks**: particles, trails, lightning, light; the panel for settings; picture sheets | The shortest way from a graph to a spell in a game | begun |
| 4 | **Gas**: smoke, fire, explosions; the grid, the pressure solver, drawing of volumes | Needs the grid, but no surface | begun |
| 5 | **Liquid**: water to lava, surfaces, foam and spray | Needs the grid, the pressure solver and particles together | begun |
| 6 | **Together**: solvers that push, light, burn and wet each other | Needs all of them | |
| 7 | **Film**: OpenVDB, Alembic, path-traced pictures, simulations larger than the memory of the graphics card | | |
| 8 | **Engines**: sparks that run live in Astra Engine; import for Godot, Unity and Unreal | | |

## Risks

| Risk | What we do |
|---|---|
| **Too much at once.** Four solvers are four products elsewhere. | One step at a time, each finished before the next. Solvers share the ground, the grid, drawing and exports, so the fourth costs far less than the first |
| Graphics cards and drivers differ | One path that needs only what all have; faster paths are extras that must give the same result. CI on three systems |
| No Windows or Linux machine with a real graphics card has run this yet | CI there uses software drivers, which show errors but not speed. Somebody has to measure |
| Patents on methods for simulation and drawing. **No full search was made.** | Our own designs, from published research. A search by a professional belongs before a 1.0 |
| Code under the GPL is easy to look into | The clean room rule in `CLAUDE.md` |
| Effects from strangers could ask for all memory | Limits, and an estimate before anything is allocated |

## Open questions

- Whether an own writer for OpenVDB files is less work and risk than binding the C++ library.
- Whether the parts that the editors of Terrain, Tree and VFX share should become a crate of Astra. This is the third user.
