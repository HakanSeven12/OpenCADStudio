---
summary: Drives a design vehicle along a path and draws its wheel tracks, body corner tracks, swept envelope and body outlines, and checks the steering angle the path needs.
related: CREATEALIGNMENT, CREATEINTERSECTION, CREATECURBRETURN
ribbon: Civil tab › Design panel
---
## Usage
1. Pick the path the middle of the front axle follows: a line, arc, polyline or spline (an alignment's polyline, a kerb offset, a sketched manoeuvre).
2. Choose the vehicle:

| Option | Vehicle | Length | Width | Wheelbase | Lock |
|---|---|---|---|---|---|
| **Car** | passenger car | 4.70 m | 1.80 m | 2.70 m | 35° |
| **Van** | delivery van | 6.90 m | 2.10 m | 3.95 m | 36° |
| **Truck** | rigid truck | 10.00 m | 2.50 m | 6.10 m | 35° |
| **Bus** | city bus | 12.00 m | 2.55 m | 6.00 m | 42° |
| **Articulated** | tractor with a 13.6 m semi-trailer | 16.50 m | 2.55 m | 3.80 m + 7.70 m | 35° |
| **Refuse** | refuse collection truck | 9.90 m | 2.50 m | 4.80 m | 40° |

3. Type how often the body outline is drawn along the path, in metres (0 for none). Enter takes 5 m.

The vehicle starts lined up with the path's first segment and drives to its end. The drawing gets, on the current layer:

| Colour | What |
|---|---|
| red | the envelope: the outline of the whole area the bodies sweep |
| yellow | the tracks of the outer tyre edges of every axle |
| cyan | the tracks of the four body corners of every unit |
| grey | the body outlines at the interval asked for |

The command line then gives the largest steering angle the path asks for and where, and says when it is more than the vehicle's lock: the vehicle cannot follow the path there.

## Notes
- The front axle follows the path exactly. Every axle behind it is pulled along as a towed axle is (a tractrix), which is how the rear wheels cut inside a turn.
- Distances are read in the drawing's units (INSUNITS; a unitless drawing is in metres).
- The path is driven forwards only. To check a reversing manoeuvre, draw its path from the end the vehicle's front reaches first.
