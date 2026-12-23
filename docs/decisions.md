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
| 2026-12-23 | A graph of our own instead of the node editor of Astra. | The owner chose a look that its themes cannot give, and forces have to meet in one input. The canvas below it is still Astra's. |
| 2026-12-23 | Pins are coloured by what they carry; wires are grey until the pointer is on them. | Colour shows what fits. Coloured wires as well would be loud in a large graph. |
| 2026-12-23 | Icons from Phosphor (MIT), as its font. | The owner prefers a library to icons of our own. The font needs no code for SVG and stays sharp at every zoom. The price is 570 KB in the program. |
| 2026-12-23 | A wire with a number can be dropped on a card, which asks what it should drive. | A pin for every number would make cards long. The pin appears once something is linked. |
| 2026-12-23 | Sorting by four bits a round, in groups of 1,024 keys that are ordered inside the group first. Running sums inside a group go over 16 rows of 16. | Radix sorting with counters and running sums is long known. The row sums and how groups are ordered are our own; they need three barriers, where a tree needs sixteen. Faster known sorts let groups wait for each other, which not every graphics card allows, Apple's among them. |
| 2026-12-23 | `vfx-gpu` uses `wgpu` directly, with `bytemuck` and `pollster`. | It must work without the window, and has to be the same `wgpu` as in Astra to share its device. |
| 2026-12-23 | `vfx-draw` uses `glam` for points and turns, as Astra Tree does. | Small, without `unsafe` of ours, and known here. |
| 2026-12-23 | The floor is computed for each pixel; lines are smoothed in their shader. | No mesh for the floor, it has no end, and nothing needs several samples for each pixel. |
| 2026-12-23 | Particles lie in a ring by number, and the processor knows both of its ends from the plan. | All that start together are dead by the same step, so there is no list of free places, no counting and nothing to read back. The price: a place stays taken for the full life, though particles live for 75 to 100 % of it. |
| 2026-12-23 | How many start in a step is rounded with multiples of the golden ratio. | Right on average, evenly spread, and a pure function of the step: nothing has to be remembered. |
| 2026-12-23 | Turbulence is a sum of nine waves that push across their direction, each size bending the next smaller one. | From *Curl-noise* (Bridson 2007) we take the aim: swirls that neither gather nor scatter. It takes the curl of a noise; ours needs no noise and no curl, only nine cosines. The bending lets a little gathering in, which particles do not show. |
| 2026-12-23 | A gradient is read from 1 at the start of a spark to 0 at its end. | The same colours then fit sparks and fire: hot is 1. |
| 2026-12-23 | Particles are drawn as light that adds up, in 16-bit floats, with a halo from halved pictures. | Order does not matter, so nothing has to be sorted for sparks. Smoke and dust will need another way. |
| 2026-12-23 | After an edit, the steps since the oldest living particle started are done again. | The picture is, bit for bit, what the changed effect would have led to, also when paused. It costs one lifetime, not the whole past: 6 to 8 ms for *Fireball* on an Apple M4. |
| 2026-12-23 | Changes of one setting within 0.8 s are one step to undo. | A drag makes hundreds. |
| 2026-12-23 | Our own bar for gradients instead of Astra's editor. | Astra mixes colours in another way than the effect and always wants a colour at both ends. The bar has to show what the effect will have. |
| 2026-12-23 | Lightning is a formula: every point of a bolt, its forks and twigs is computed alone, from a random number. | Reed and Wyvill (1994) grow branches one after the other, and dielectric breakdown (1984) solves a field for every bit of growth. We take from them how it looks: forks at small angles, a dim leader before the flash. The formula has no order, so all pieces are made at once, and any moment can be shown without those before it. |
| 2026-12-23 | Pieces of glowing lines fade in at one end just as the next one fades out there. | They are added up, and otherwise every joint would be a bright knot. |
| 2026-12-23 | The camera moves only by hand, or when asked to show everything. | It followed the size of the effect, so turning a node off made the view jump. |
| 2026-12-23 | The window is arranged as in LiquiGen: view and timeline at the left, graph and settings at the right. Names of panels have 12 px, titles of cards 14. | The owner's choice. |
| 2026-12-23 | A curve is a cubic with a value and two slopes at each point, cut off at 0 and 1. | It has exactly one value everywhere, however it is drawn. A free Bézier curve can turn back and would have to be solved for each place. |
| 2026-12-23 | Curves over a life are written into the 64 colours that a solver gives, with the size as the fourth number. | Drawing already reads one of them for each particle, so they cost nothing more. |
| 2026-12-23 | A note is a kind of node without pins. | Selecting, moving, copying, undoing and saving work without code of their own. |
| 2026-12-23 | What is not saved is written to a folder of the program after 0.7 s without changes, one place for each open window. | Astra closes a window without asking the program, and crashes do not ask either. |
| 2026-12-23 | The clipboard has nodes as the text of a file. | It works between windows, and is checked like a file. |
| 2026-12-23 | Coarser grids for the pressure are the same blocks with 4, 2 and 1 cells along each side, and then small grids of the whole space. | That coarser grids help is long known (multigrid; McAdams, Sifakis and Teran 2010 for fluids). Ours needs no map or list of its own for any level: the one map serves all of them. |
| 2026-12-23 | One round over these grids in a step, from the pressure of the step before. | Two rounds leak seven to nine times less, but one already leaves only 0.1 % of the highest speed, and saves about a fifth of the whole step. |
| 2026-12-23 | Moving takes back the blur of reading between cells: f (1 - f) / 2 of the second difference along each axis, kept between the values around it. | *Stable fluids* (Stam 1999) reads back along the flow, and blurs. Usual corrections move everything back and forth again. The blur is known beforehand, so three more reads are enough. *Swirl* takes back a little more than was lost. |
| 2026-12-23 | Sources are uneven, by smooth random numbers from the seed. | A perfectly even source makes a perfectly round cloud, which nothing in nature is. |
| 2026-12-23 | Soot glows with the colours of fire while it burns, and reflects light only after that. | Drawn as two things on top of each other, grey smoke hid the flames. |
| 2026-12-23 | Forces push air only where there is smoke, heat or fuel. | Gravity would otherwise make a wind that blows everything down. |
| 2026-12-23 | Where a second step in a frame makes the next frame later, there is one a frame for a while. | A late frame asked for more steps, which made the next one later still: smoke stuttered and never came out of it. Now it plays a little slower instead. |
| 2026-12-23 | A little smoke is lost however thin it is, and air with less than 2 % of smoke gets no blocks. | A third to a half of all blocks held a veil that nobody saw. |
| 2026-12-23 | Fire lights smoke by one sum for each block, gathered from the 125 blocks around. | Fire is soft and large, so its light may be coarse. It costs one pass over blocks, not over cells. |
| 2026-12-23 | Of all particles or pieces of lines, 24 spread evenly over them stand for the light of all. | The card picks them itself, and the cost does not grow with their number. |
| 2026-12-23 | Drawing smoke also gives the distances at which a quarter, a half and three quarters of what is behind are hidden. | So sparks and lightning find their place in smoke with one read, in any number, without sorting. |
| 2026-12-23 | Particles and lines leave marks in cells, of which the largest counts, and cells soak them up. | Many can touch one cell at once. A largest whole number does not depend on the order, so results repeat. |
| 2026-12-23 | Where smoke comes from sparks or lightning, these wait for it. | Every step of the smoke needs them as they were in that step. |
| 2026-12-23 | Each particle has a weight, asked for by its number and never stored. It decides size, hold of the air and life together, and bursts fly in uneven jets. | With one speed for all, sparks made a perfect dome, which looked false. |
| 2026-12-23 | The profiler plays the effect three times, and every eight steps count as in the turn that was fastest there, with all parts from that turn. | Other programs and a card that rests only ever add time. The shortest time of each part on its own adds up to less than any turn took. |
| 2026-12-23 | A pass counts for what it adds to the end of all before it. | Passes overlap, so from beginning to end they also contain waiting: the halo seemed to take 138 ms. Now the sum is a little below the time that really went by. |
| 2026-12-23 | Smoke is drawn at half the size, with a start of its own for each pixel. | It is soft, so it hardly shows, and there are a quarter of the pixels. |
| 2026-12-23 | All particles write their place into the same row of a ring at the same moment, for trails that bend. | Nothing is shifted, and one number tells the newest row for all of them. |
| 2026-12-23 | Eight numbers in a row are a family. Where the first is to burst, the others fly unseen in the same place, by the same chances, until then. | Bursting needs no new memory, no counting on the card and no message to the processor, and the same moment always looks the same. |
| 2026-12-23 | Where wind takes particles along, they and the gas are computed step by step together, also after a jump in time. | Every step needs the flow as it was then. |
| 2026-12-23 | Two free cells around smoke, not three. | 7 % fewer cells. One would save 3 % more and leave the air no room to give way. |
| 2026-12-23 | Drops are added to their own cell only: their number, their middle, their speed and paint, as whole numbers. Each face takes the 27 cells around it as if all drops of one were in their middle. | Particle-in-cell methods (Zhu and Bridson 2005) add each drop to 24 faces with weights, about 50 additions. Ours needs 5, or 7 with paint, and no order can change the result. |
| 2026-12-23 | Drops are sorted by block in every part of a step, by counting. | It keeps memory reads close together, and drops that are gone fall out by themselves. |
| 2026-12-23 | A drop in a block with less than 56 of them, and with no fuller one beside it, is spray: it flies without cells. | Single drops asked for most of the memory and time: 40,000 of them filled 2 million cells. |
| 2026-12-23 | The pressure of a liquid uses the levels of the gas. Air within a coarse cell counts twice there. | It is as near for a coarse cell as for a fine one, while coarse cells are twice as far apart. With less, the pressure at the surface ran away. |
| 2026-12-23 | A face that lies along a wall is open or closed, never half. | A floor exactly between two cells was half open, and liquid seeped in until it had lost half of its volume. |
| 2026-12-23 | Where drops are too many or too few over a cell and its neighbours, 6 % of the difference leaves in each part of a step. | They drift together over time. The number in one cell alone is mostly chance, and correcting that kept the liquid from resting. |
| 2026-12-23 | Thick liquid evens out its speeds in eight rounds of different sizes (super time stepping, Alexiades and others 1996), in the order in which errors never grow. | They do the work of 28 equal ones. |
| 2026-12-23 | The surface is the distance to the middle of the drops around a cell (after Zhu and Bridson 2005), made from the sums of cells and smoothed only where there are many. | No drop has to be looked at again, and single drops do not vanish. |
| 2026-12-23 | Two words for each block say which of its parts of 2 x 2 x 2 cells are near drops, and two more which can hold surface. | Cells far from drops are not worked on, and rays jump over parts without surface: 15 % less for the whole of *Splash* (M4, 17.4 to 15.0 ms on average). |
