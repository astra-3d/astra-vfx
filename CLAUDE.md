# Astra VFX

A tool for visual effects (liquid, smoke, fire, lightning, particles), built with the [Astra](https://github.com/astra-3d/astra-gui) GUI framework. Sister of Astra Terrain and Astra Tree, and looks like them. `PROJECT.md` has the road, `docs/architecture.md` the design, `docs/status.md` what is real.

## Rules that are easy to break

- **Our own algorithms.** Learn from papers (`docs/papers.md`), then design. What was taken from a paper and what is different goes into `docs/decisions.md`.
- **Clean room.** LiquiGen, EmberGen, Houdini and the like are known only from their public documentation. Never read, copy or translate code under the GPL (Blender, Mantaflow and others) or without a licence, nor presets or assets.
- **Layers.** `vfx-model` < `vfx-plan`, `vfx-gpu` < `vfx-spark`, `vfx-flow` < `vfx-draw` < `vfx-export` < `astra-vfx`. The two solver crates do not know each other. Only `astra-vfx` knows Astra GUI. A test checks it.
- **The waist.** Drawing and exports take points, lines, volumes and surfaces, never a solver.
- **The rules of speed** in `docs/architecture.md`: nothing waits for the processor while playing, no allocation while playing, only where something is.
- **No tree of blocks, and no patching of the block map** between steps. It is flat and made anew. Changing that is a decision for the owner, not for a commit.
- **Performance numbers are targets** until something measured them; then say on which machine. `astra-vfx --example NAME --profile` says what every part costs; look before and after a change.
- **Three systems.** The base path uses only what Metal, Vulkan and DirectX 12 all have through wgpu. Extras are optional and tested against the base.
- **Saved effects.** Kinds, pins, settings and choices are read by key; renaming one breaks files.
- **The table** in `kind.rs` is the one place for nodes. After a change run `UPDATE_DOCS=1 cargo test -p vfx-model --test nodes`.
- **Same numbers everywhere.** `vfx-model` and `vfx-plan` use `libm`, never `f32::sin` and the like, and walk through no hash maps.
- **Untrusted files.** Everything read is checked, with limits. Nothing in a file is ever run.
- **`docs/status.md` is honest.** A node that does nothing yet is listed there.

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` must pass before a commit.
