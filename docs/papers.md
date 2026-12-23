# Papers

We learn from published research and design our own algorithms. So this list is for ideas, comparisons and tests, not a list of what gets copied. Source code that comes with a paper is not read unless its licence is MIT, Apache-2.0, BSD or similar.

The entries were checked against the registry of papers (Crossref) on 23 December 2026, except where noted. **None of them has been worked through line by line yet**; so far we used what is generally known of them. That happens in the step that needs it, and what we took and what we do differently is then written into [decisions.md](decisions.md).

| For | Paper | Question it helps with |
|---|---|---|
| Grid | [Stable fluids](https://doi.org/10.1145/311535.311548), Stam 1999 | The base that everything is compared with |
| Grid | [Visual simulation of smoke](https://doi.org/10.1145/383259.383260), Fedkiw, Stam, Jensen 2001 | Keeping small swirls |
| Grid | [An advection-reflection solver](https://doi.org/10.1145/3197517.3201324), Zehnder, Narain, Thomaszewski 2018 | Losing less energy per step |
| Grid | [Fluid simulation on particle flow maps](https://doi.org/10.1145/3658180), Zhou and others 2024 | Keeping swirls much longer, and what that costs |
| Grid | [Wavelet turbulence](https://doi.org/10.1145/1399504.1360649), Kim and others 2008 | Detail finer than the grid |
| Sparse storage | [VDB](https://doi.org/10.1145/2487228.2487235), Museth 2013; [SPGrid](https://doi.org/10.1145/2661229.2661269), Setaluri and others 2014 | How others store sparse volumes. Ours is flat and rebuilt at every step |
| Pressure | A parallel multigrid Poisson solver for fluids simulation on large grids, McAdams, Sifakis, Teran 2010 *(not found in the registry)* | Multigrid with free surfaces and obstacles |
| Obstacles | [Variational solid-fluid coupling](https://doi.org/10.1145/1275808.1276502), Batty, Bertails, Bridson 2007 | Obstacles that cut through cells |
| Fire | [Physically based modeling and animation of fire](https://doi.org/10.1145/566570.566643), Nguyen, Fedkiw, Jensen 2002; [Physics-based combustion simulation](https://doi.org/10.1145/3526213), Nielsen and others 2022 | What fuel, heat and expansion do |
| Liquid | [Animating sand as a fluid](https://doi.org/10.1145/1186822.1073298), Zhu, Bridson 2005; [The affine particle-in-cell method](https://doi.org/10.1145/2766996), Jiang and others 2015 | Moving between particles and grid without noise or loss |
| Liquid | Constrained elastic surface nets, Gibson 1998 | A surface as pieces between corners, one corner in a cell |
| Liquid | Mipmapping normal maps, Toksvig 2005 | Bright spots on what is rough below a pixel |
| Liquid | Bump mapping unparametrized surfaces on the GPU, Mikkelsen 2010 *(from memory, not looked up)* | Relief on lava without coordinates on it |
| Liquid | [Ropy pahoehoe: surface folding of a viscous fluid](https://pure.psu.edu/en/publications/ropy-pahoehoe-surface-folding-of-a-viscous-fluid/), Fink and Fletcher 1978 | Folds lie across the flow, in two sizes of about 5 to 1. Only these facts are used, not its equations |
| Liquid | [Preserving fluid sheets with adaptively sampled anisotropic particles](https://doi.org/10.1109/TVCG.2012.87), Ando, Thürey, Tsuruno 2012 | Finding thin sheets and filling them. Not used so far |
| Liquid | [Narrow band FLIP](https://doi.org/10.1111/cgf.12825), Ferstl and others 2016 | Particles only near the surface |
| Surface | [Anisotropic kernels](https://doi.org/10.1145/2421636.2421641), Yu, Turk 2013; [Dual contouring](https://doi.org/10.1145/566570.566586), Ju and others 2002 | Smooth sheets instead of blobs; sharp edges |
| Foam | [Unified spray, foam and air bubbles](https://doi.org/10.1007/s00371-012-0697-9), Ihmsen and others 2012 | Where foam starts, and that it falls, floats or rises |
| Particles | [Curl-noise](https://doi.org/10.1145/1275808.1276435), Bridson and others 2007 | Swirls without a simulation |
| Lightning | [Dielectric breakdown](https://doi.org/10.1103/physrevlett.52.1033), Niemeyer, Pietronero, Wiesmann 1984; [Visual simulation of lightning](https://doi.org/10.1145/192161.192256), Reed, Wyvill 1994; [Fast animation of lightning](https://doi.org/10.1109/tvcg.2007.38), Kim, Lin 2007 | Branches that look real, and quickly |
| Drawing | [Spectral and decomposition tracking](https://doi.org/10.1145/3072959.3073665), Kutz and others 2017 | Smoke and fire for film |
