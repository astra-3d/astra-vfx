# Nodes

Written from the table in `crates/vfx-model/src/kind.rs`; do not edit. [status.md](status.md) says which of them do something already.

Every number can be driven by a link instead of being typed. Inputs with a + take many links.

## Shapes

### Shape

A simple body: where something starts, what is in the way, or where a force works.

- Gives: Shape (Shape)

| Setting | Default | Values | |
|---|---|---|---|
| Form | Ball | Ball, Box, Cylinder, Cone, Capsule, Ring | What it looks like. |
| Width | 1 m | 0.001 to 10000 | Its size from left to right. |
| Height | 1 m | 0.001 to 10000 | Its size from bottom to top. |
| Depth | 1 m | 0.001 to 10000 | Its size from back to front. |
| X | 0 m | -10000 to 10000 | Place from left to right. |
| Y | 0 m | -10000 to 10000 | Height above the ground. |
| Z | 0 m | -10000 to 10000 | Place from back to front. |
| Turn X | 0 ° | -360 to 360 | Turns it around the X axis, before Y and Z. |
| Turn Y | 0 ° | -360 to 360 | Turns it around the upright axis. |
| Turn Z | 0 ° | -360 to 360 | Turns it around the Z axis, after X and Y. |
| Look | Outline | Outline, Rock | Whether it is only a help and never in a picture, or part of the scene as dark rock. Rocks that touch melt into each other. |

### Source

Sets matter free, from shapes or from the results of another solver, such as smoke along lightning.

- Takes: Shapes+ (Shape), Points+ (Points), Lines+ (Lines)
- Gives: Source (Source)

| Setting | Default | Values | |
|---|---|---|---|
| From | Inside | Inside, Skin | Whether matter starts in the whole shape or on its skin. |
| Amount | 1 | 0 to 100 | How much comes out. Drive it with an envelope for a burst. |
| Heat | 0 | 0 to 10 | How hot it is. Hot gas rises. |
| Fuel | 0 | 0 to 10 | How much of it can burn. |
| Speed | 0 m/s | -1000 to 1000 | How fast it leaves the shape, outwards. |

## Forces

### Push

Pushes evenly in one direction, such as gravity or wind.

- Takes: Within+ (Shape)
- Gives: Force (Force)

| Setting | Default | Values | |
|---|---|---|---|
| X | 0 m/s² | -1000 to 1000 | How strongly to the right. |
| Y | -9.81 m/s² | -1000 to 1000 | How strongly upwards. Gravity is -9.81. |
| Z | 0 m/s² | -1000 to 1000 | How strongly to the front. |

### Pull

Pulls towards a place, or pushes away from it.

- Takes: Within+ (Shape)
- Gives: Force (Force)

| Setting | Default | Values | |
|---|---|---|---|
| Strength | 10 m/s² | -1000 to 1000 | How strongly. Below zero it pushes away. |
| Reach | 5 m | 0.001 to 10000 | How far away it is half as strong. |
| X | 0 m | -10000 to 10000 | Place from left to right. |
| Y | 0 m | -10000 to 10000 | Height above the ground. |
| Z | 0 m | -10000 to 10000 | Place from back to front. |

### Vortex

Turns everything around an axis, such as a whirl or a portal.

- Takes: Within+ (Shape)
- Gives: Force (Force)

| Setting | Default | Values | |
|---|---|---|---|
| Strength | 10 m/s² | -1000 to 1000 | How strongly. Below zero it turns the other way. |
| Reach | 2 m | 0.001 to 10000 | How far from the axis it is half as strong. |
| X | 0 m | -10000 to 10000 | Place from left to right. |
| Y | 0 m | -10000 to 10000 | Height above the ground. |
| Z | 0 m | -10000 to 10000 | Place from back to front. |
| Turn X | 0 ° | -360 to 360 | Turns it around the X axis, before Y and Z. |
| Turn Y | 0 ° | -360 to 360 | Turns it around the upright axis. |
| Turn Z | 0 ° | -360 to 360 | Turns it around the Z axis, after X and Y. |

### Turbulence

Stirs with swirls that change over time.

- Takes: Within+ (Shape)
- Gives: Force (Force)

| Setting | Default | Values | |
|---|---|---|---|
| Strength | 5 m/s² | 0 to 1000 | How strongly. |
| Size | 1 m | 0.001 to 1000 | How large the largest swirls are. |
| Change | 0.5 1/s | 0 to 100 | How quickly the swirls change. |

### Drag

Slows everything down, as thick air does.

- Takes: Within+ (Shape)
- Gives: Force (Force)

| Setting | Default | Values | |
|---|---|---|---|
| Strength | 1 1/s | 0 to 100 | How strongly. |

## Solvers

### Liquid

Water, blood, slime or lava, with a surface and foam.

- Takes: Sources+ (Source), Forces+ (Force), Colliders+ (Shape), Drains+ (Shape), Color (Color)
- Gives: Surface (Surface), Foam (Points)

| Setting | Default | Values | |
|---|---|---|---|
| Cell size | 0.05 m | 0.001 to 10 | The smallest thing that can be seen. Half of it takes about eight times the memory. |
| Thickness | 0 | 0 to 1 | From water at 0 over honey to something that hardly flows. |
| Tension | 0.1 | 0 to 1 | How much the surface pulls together into drops. |
| Splash | 0.95 | 0 to 1 | How lively it is. Less is calmer. |
| Glow | 0 | 0 to 100 | How brightly it glows while it is hot, as lava does. It gets dark and stiff where it cools. At 0 it is not hot at all. |
| Cool | 0.5 1/s | 0 to 100 | How quickly the skin of what glows cools down. |
| Foam | 0.5 | 0 to 1 | How much foam comes up where liquid runs into liquid. |

### Gas

Smoke, dust, fire and explosions.

- Takes: Sources+ (Source), Forces+ (Force), Colliders+ (Shape), Smoke color (Color), Fire color (Color)
- Gives: Volume (Volume)

| Setting | Default | Values | |
|---|---|---|---|
| Cell size | 0.05 m | 0.001 to 10 | The smallest thing that can be seen. Half of it takes about eight times the memory. |
| Rise | 1 | -10 to 10 | How strongly heat rises. |
| Swirl | 0.3 | 0 to 1 | How much small swirls are kept alive. |
| Burn rate | 2 1/s | 0 to 100 | How quickly fuel burns. |
| Air | 0.05 | 0 to 1 | How much air is in the fuel already. At 0 it burns only where it meets air, in tongues; at 1 all at once, as in an explosion. |
| Flicker | 0.5 | 0 to 3 | How unevenly heat rises. This tears flames into tongues. |
| Brightness | 1 | 0 to 100 | How brightly its fire shines. It is the same as long as the effect plays. |
| Soot | 0.35 | 0 to 5 | How much smoke is left of what burns. |
| Spread | 1 | 0 to 100 | How much burning gas expands. High for explosions. |
| Fade | 0.2 1/s | 0 to 100 | How quickly smoke vanishes. |
| Cool | 0.5 1/s | 0 to 100 | How quickly it cools down. |

### Particles

Sparks, embers, snow and magic dust, with trails.

- Takes: Sources+ (Source), Forces+ (Force), Colliders+ (Shape), Wind (Volume), Color (Color)
- Gives: Points (Points), Trails (Lines)

| Setting | Default | Values | |
|---|---|---|---|
| Rate | 1000 1/s | 0 to 10000000 | How many start in a second, where the source has the amount 1. |
| Life | 2 s | 0.01 to 600 | How long one of them lasts. |
| Size | 0.02 m | 0.0001 to 100 | How large one is. |
| Variety | 0.5 | 0 to 1 | How different they are. Most get small, slow and short-lived, few large and fast, and they fly in uneven jets. |
| Trail | 0 s | 0 to 60 | How long its trail stays. |
| Bounce | 0.3 | 0 to 1 | How much speed is left after it hits something. |
| Splits | 0 | 0 to 1 | How many burst into smaller ones on their way, so that they branch. Until then there are fewer to see. |
| Carry | 4 1/s | 0 to 1000 | How strongly the smoke or fire linked to Wind takes it along. |
| Size over life | Always high | a curve | How large it is from its start to its end, as a share of its size. |
| Light over life | Always high | a curve | How bright it is from its start to its end. |

### Lightning

Thunderbolts, arcs and beams that branch from one shape to another.

- Takes: Start (Shape), End (Shape), Colliders+ (Shape), Color (Color)
- Gives: Lines (Lines)

| Setting | Default | Values | |
|---|---|---|---|
| Rate | 4 1/s | 0 to 1000 | How many strike in a second. |
| Life | 0.2 s | 0.001 to 60 | How long one glows. |
| Jagged | 0.5 | 0 to 1 | How far it leaves the straight line. |
| Branches | 0.4 | 0 to 1 | How often it divides. |
| Width | 0.02 m | 0.0001 to 100 | How thick the main bolt is. |
| Width over life | Always high | a curve | How thick it is from its start to its end, as a share of its width. |
| Light over life | Always high | a curve | How bright it is from its start to its end, besides its flicker. |

## Notes

### Note

A frame with a title that keeps nodes together. It changes nothing.


| Setting | Default | Values | |
|---|---|---|---|
| Width | 320 | 80 to 100000 | How wide the frame is. |
| Height | 220 | 60 to 100000 | How high the frame is. |

## Values

### Gradient

Colours from 0 to 1: a spark begins at 1 and dies at 0, and a flame has them by its heat.

- Gives: Color (Color)

| Setting | Default | Values | |
|---|---|---|---|
| Colors | #000000 to #ffffff | colours | The colours, and how they blend into each other. |

### Wave

A number that goes up and down again and again.

- Gives: Number (Number)

| Setting | Default | Values | |
|---|---|---|---|
| Form | Sine | Sine, Triangle, Saw, Square | How it goes from low to high and back. |
| Low | 0 | -1000000 to 1000000 | The lowest value. |
| High | 1 | -1000000 to 1000000 | The highest value. |
| Period | 1 s | 0.001 to 10000 | How long until it repeats. |
| Shift | 0 s | -10000 to 10000 | Lets it start later. |

### Envelope

A number that rises, stays and falls once: the burst of a spell.

- Gives: Number (Number)

| Setting | Default | Values | |
|---|---|---|---|
| Rest | 0 | -1000000 to 1000000 | The value before and after. |
| Peak | 1 | -1000000 to 1000000 | The value at the top. |
| Start | 0 s | 0 to 10000 | When it begins to rise. |
| Rise | 0.1 s | 0 to 10000 | How long it rises. |
| Hold | 0.5 s | 0 to 10000 | How long it stays at the top. |
| Fall | 0.5 s | 0 to 10000 | How long it falls. |

### Curve

A number that follows a curve you draw: any way of changing over time.

- Gives: Number (Number)

| Setting | Default | Values | |
|---|---|---|---|
| Curve | Softly up | a curve | The way from low to high, from its start to its end. |
| Low | 0 | -1000000 to 1000000 | The value at the bottom of the curve. |
| High | 1 | -1000000 to 1000000 | The value at the top of the curve. |
| Start | 0 s | 0 to 10000 | When it begins. |
| Duration | 1 s | 0.001 to 10000 | How long it takes from start to end. |
| Repeat | Once | Once, Again, Back and forth | What happens at its end. |

## Look

### Light

A lamp or the sun. Points and lines can shine too, such as lightning in a cloud.

- Takes: Color (Color), Points+ (Points), Lines+ (Lines)
- Gives: Light (Light)

| Setting | Default | Values | |
|---|---|---|---|
| Form | Lamp | Lamp, Sun | Shines from a place, or from far away in one direction. |
| Strength | 1 | 0 to 1000000 | How bright it is. |
| X | 0 m | -10000 to 10000 | Place from left to right. |
| Y | 0 m | -10000 to 10000 | Height above the ground. |
| Z | 0 m | -10000 to 10000 | Place from back to front. |
| Turn X | 0 ° | -360 to 360 | Turns it around the X axis, before Y and Z. |
| Turn Y | 0 ° | -360 to 360 | Turns it around the upright axis. |

### Scene

Puts everything that should be seen into one picture, with its lights.

- Takes: Volumes+ (Volume), Surfaces+ (Surface), Points+ (Points), Lines+ (Lines), Lights+ (Light)
- Gives: Picture (Picture)

## Export

### Picture Sheet

Writes the frames next to each other into one picture, as games use them.

- Takes: Picture (Picture)

| Setting | Default | Values | |
|---|---|---|---|
| Columns | 8 | 1 to 64 | How many frames lie next to each other. |
| Rows | 8 | 1 to 64 | How many frames lie below each other. |
| Frame size | 256 px | 16 to 4096 | The width and height of a frame. |
| Loop | 2 s | 0.1 to 10 | For an effect without an end: after about how long it begins again, without a jump. |

### Volume Files

Writes smoke and fire as OpenVDB files, one for each frame, as programs for film read them.

- Takes: Volume (Volume)

| Setting | Default | Values | |
|---|---|---|---|
| Frames a second | 30 | 1 to 60 | How many files there are for a second. |
| Time | 4 s | 0.1 to 60 | How much is written of an effect without an end. |
| Up | Y | Y, Z | Which axis points up: Y for Houdini and Maya, Z for Blender. |
