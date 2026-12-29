---
summary: Drives a design vehicle along a path and draws its swept envelope, wheel and body corner tracks and body outlines, with warnings where the vehicle cannot follow.
related: CREATEALIGNMENT, CREATEINTERSECTION, CREATECURBRETURN
ribbon: Analyze tab (Civil workspace) › Design panel
---
## Usage
1. Give the path the middle of the front axle follows, one of:
   - pick a line, arc, polyline or spline (an alignment's polyline, a kerb offset, a sketched manoeuvre);
   - **Points**: lay the drive out after choosing the vehicle (step 4);
   - **Regenerate**: pick any object SWEPTPATH drew to draw that run again (see below).
2. Choose the vehicle:

| Option | Vehicle | Length | Width | Wheelbase | Lock |
|---|---|---|---|---|---|
| **Car** | passenger car | 4.70 m | 1.80 m | 2.70 m | 35° |
| **Van** | delivery van | 6.90 m | 2.10 m | 3.95 m | 36° |
| **Truck** | rigid truck | 10.00 m | 2.50 m | 6.10 m | 35° |
| **Bus** | city bus | 12.00 m | 2.55 m | 6.00 m | 42° |
| **Articulated** | tractor with a 13.6 m semi-trailer | 16.50 m | 2.55 m | 3.80 m + 7.70 m | 35° (70° between tractor and trailer) |
| **Refuse** | refuse collection truck | 9.90 m | 2.50 m | 4.80 m | 40° |
| **Custom** | your own: wheelbase, overhangs, width, track, lock, and optionally a trailer with its coupling, wheelbase, overhangs and largest articulation | | | | |

   A custom vehicle is offered again for the rest of the session, and every object drawn keeps its values.
3. Type how often a body outline is drawn along the path, in metres. The start and the end are always drawn; 0 draws only those.
4. With **Points**: pick where the front axle starts, then the direction it faces, then each point to drive to, and press Enter when done. From each point the vehicle turns as tightly as it can (2 % short of full lock) until it faces the next point, then drives straight to it; a point inside its turning circle is refused. The drive is drawn as a polyline on its own layer.

The vehicle starts lined up with the path and drives to its end. The drawing gets, in one undo step:

| Layer | Colour | What |
|---|---|---|
| SWEPTPATH-ENVELOPE | red | the outline of the whole area the bodies sweep |
| SWEPTPATH-WHEELS | yellow | the tracks of the outer tyre edges of every axle |
| SWEPTPATH-CORNERS | cyan | the tracks of the four body corners of every unit |
| SWEPTPATH-OUTLINES | grey | the body outlines at the start, the end and the interval |
| SWEPTPATH-WARNINGS | red | a circle where the path first asks for more steering than the lock, or a trailer turns more than its largest articulation |
| SWEPTPATH-PATH | white | the drive laid out with **Points** |

The command line gives the largest steering angle the path asks for and where, and says when the vehicle cannot follow it.

## Regenerate
Every object SWEPTPATH draws stores the vehicle, the outline interval and its path. After editing the path (or the **Points** drive), run SWEPTPATH, choose **Regenerate** and pick any of the run's objects: the run is drawn again along the path as it is now, in one undo step.

## Notes
- The front axle follows the path exactly. Every axle behind it is pulled along as a towed axle is (a tractrix), which is how the rear wheels cut inside a turn; a trailer follows its coupling the same way.
- Distances are read in the drawing's units (INSUNITS; a unitless drawing is in metres).
- The path is driven forwards only. To check a reversing manoeuvre, draw its path from the end the vehicle's front reaches first.
