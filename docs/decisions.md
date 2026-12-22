# Decisions

| Date | Decision | Reason |
|---|---|---|
| 2026-12-23 | One program for all effects, not one for liquids. | A spell is made of several. Liquid and gas share most of their code anyway. |
| 2026-12-23 | Solvers, drawing and exports meet only in points, lines, volumes and surfaces. | A new solver gets every export at once, and a new export works for every solver. |
| 2026-12-23 | Papers for learning, our own algorithms, clean room. | The licence is MIT or Apache-2.0, for products that are sold too. |
| 2026-12-23 | wgpu and WGSL for all computing. No CUDA. | Windows, Linux and macOS, and every brand. Astra GUI uses the same device, so results are drawn without copies. |
| 2026-12-23 | One implementation, on the graphics card. | Two would drift apart. Software drivers cover machines without one. |
| 2026-12-23 | A flat map of blocks, made anew at every step. No tree of nodes that is updated from step to step. | One read finds a cell, nothing can go stale, and moving to the new layout comes free. The price is a map for the whole space: 8 MiB for 1024³ cells. |
| 2026-12-23 | Gas and liquid are one crate with one pressure solver. | It takes most of the time in both. |
| 2026-12-23 | Particles, trails and lightning are a crate of their own. | They are cheap enough to run live in a game, which should not have to take the rest along. |
| 2026-12-23 | A free graph without circles. | Astra Tree has a hierarchy, as a plant is one. In an effect, one shape feeds a source and a force. |
| 2026-12-23 | Any number can be driven by a link. | Otherwise every setting that somebody wants to animate needs a pin of its own in the table. |
| 2026-12-23 | Numbers over time are functions of time, with `libm`. | They can be asked for in any order, and are the same on every system. |
| 2026-12-23 | A crate is made in the step that fills it. | Empty crates look like progress and fix borders before anybody knows them. |
| 2026-12-23 | Sparks come before gas, and gas before liquid. | Each needs what the one before it built, and spells for games are useful first. |
