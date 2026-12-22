---
summary: Rebuilds a spline or a NURBS surface with a new number of control vertices and degree.
related: CVSHOW, CONVTONURBS, SPLINEDIT, REBUILD2DCV, REBUILD2DDEGREE, REBUILD2DOPTION
---

## Usage
1. Select the splines or the surface, then press Enter.
2. For a surface, type the number of control vertices in U and V, then the degree in U and V.
3. For splines, type the number of control vertices and the degree, then press Enter to rebuild, or choose Delete input first to say whether the original spline goes (1) or stays (0).

## Notes
- A spline is refitted: the new control vertices approximate the original curve, which keeps its ends. Degree 1 gives straight segments between the control vertices.
- The command line reports how far the rebuilt curve or surface moved from the original.
- The values used for a spline become [`REBUILD2DCV`](REBUILD2DCV-System-Variable), [`REBUILD2DDEGREE`](REBUILD2DDEGREE-System-Variable) and [`REBUILD2DOPTION`](REBUILD2DOPTION-System-Variable), the next run's defaults.
