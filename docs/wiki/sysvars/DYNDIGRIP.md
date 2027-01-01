---
summary: Sets which dimensions Dynamic Input shows while a grip is stretched.
type: Integer (0–31)
saved: Program settings
default: 31 (All)
related: DYNDIVIS, DYNMODE
---

## Values
The sum of the dimensions to show:

| Value | Dimension |
|---|---|
| 1 | Resulting length |
| 2 | Length change |
| 4 | Angle |
| 8 | Angle change |
| 16 | Arc radius |

## Notes
- The boxes of the length change and the angle change have a **Δ** in front, to tell them from the length and the angle. It is not part of what you type.
- A length change typed without a sign goes the way the cursor changes the length: with the cursor nearer, the segment gets shorter. A **+** or **-** in front says it whatever the cursor does.
- A typed length or length change goes in the direction of the cursor. While the cursor is on the segment or close to it, the segment keeps its own direction.
- Applies to the end grips of a line, the end and middle grips of an arc and the vertices of a polyline. Other grips show the distance and the angle from where the grip was, and so do these with the value 0. The quadrant grips of a circle always show its radius, or its diameter after `D`, and with 2 how much it changes: a typed number is the change, with a sign or the way the cursor goes, **Tab** goes on to the radius or the diameter itself.
- At a polyline vertex, **Tab** goes through the dimensions of the segment before it, then through those of the segment after it. Arc segments are skipped.
- At the end of an arc, the lengths are along the arc and the angles are those of the end from the centre. A typed length or angle alone keeps the arc on its circle. A typed radius keeps the other end and the middle of the arc, and can go with a length or an angle.
- The middle grip of an arc shows the radius only. A typed radius keeps both ends.
- 16 applies to arcs only.
- You can also set it in Drafting Settings, on the Dynamic Input tab.
- Needs dimension input (DYNMODE 2 or 3).
